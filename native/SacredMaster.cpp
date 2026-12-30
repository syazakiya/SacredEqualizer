// Stereo effect for Equalizer APO's x64 VST host. The gain and peak ceiling
// are inseparable: if the effect cannot load the host only sees the dry EQ.
#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <new>
#include <cstddef>

namespace {
struct Effect;
using Dispatch = intptr_t (*)(Effect*, int, int, intptr_t, void*, float);
using Process = void (*)(Effect*, float**, float**, int);
struct Effect {
    int magic = 0x56737450;
    Dispatch dispatch;
    Process process;
    void (*set)(Effect*, int, float);
    float (*get)(Effect*, int);
    int programs=1, parameters=1, inputs=2, outputs=2, flags=16;
    intptr_t reserved[2]{};
    int latency=0, realtime=0, offline=0;
    float ratio=1;
    void *object=nullptr, *user=nullptr;
    int id=0x53634D34, version=4000;
    Process replace;
    void* doubles=nullptr;
    char padding[56]{};
};
static_assert(sizeof(Effect)==192 && offsetof(Effect,replace)==120);

struct Master {
    Effect effect{};
    std::atomic<float> drive{0};
};
static_assert(std::atomic<float>::is_always_lock_free);
Master& state(Effect* e) { return *static_cast<Master*>(e->object); }
void set(Effect* e,int i,float value) {
    if(i==0) state(e).drive.store(std::isfinite(value)?std::clamp(value,0.f,1.f):0.f);
}
float get(Effect* e,int i) { return i==0?state(e).drive.load():0.f; }
intptr_t dispatch(Effect* e,int op,int index,intptr_t,void* ptr,float) {
    auto& m=state(e);
    auto text=[ptr](const char* s) { if(!ptr) return 0; std::memcpy(ptr,s,std::strlen(s)+1); return 1; };
    switch(op) {
        case 0: return 1; // open
        case 1: delete &m; return 1;
        case 5: return text("Master");
        case 6: return text("dB");
        case 8: return index==0?text("Drive"):0;
        case 10: case 12: return 1; // Independent of sample rate and suspend/resume.
        case 26: return index==0;
        case 35: return 1; // effect
        case 45: case 48: return text("Sacred Master");
        case 47: return text("Sacred Equalizer");
        case 49: return 4000;
        case 58: return 2400;
        default: return 0;
    }
}

// Same transfer as Processor.Bank. No envelope, time-based boost or release:
// the very first sample after a host restart follows the same curve as any other.
double softCap(double x,double knee,double ceiling) {
    if(x<=knee) return x;
    const double above=x-knee, span=ceiling-knee;
    return knee+span*above/(span+above);
}
void process(Effect* e,float** in,float** out,int count) {
    if(!in || !out || !in[0] || !in[1] || !out[0] || !out[1]) return;
    const double drive=get(e,0);
    const double extra=std::pow(10.0,2.4*drive)-1;
    // Keep a linear component on ordinary material. Only a very quiet
    // signal gets the rest of the requested boost (bounded to .007 FS).
    const double linear=std::min(extra,.23+.24*drive);
    for(int i=0;i<count;++i) {
        const double left=std::isfinite(in[0][i])?in[0][i]:0;
        const double right=std::isfinite(in[1][i])?in[1][i]:0;
        const double peak=std::max(std::abs(left),std::abs(right));
        // Bound the absolute contribution of Master even before the final
        // stereo peak guard. At peak >= .08 this adds at most 6 dB.
        const double addition=peak*linear+softCap(peak*(extra-linear),.003,.007);
        const double boosted=peak+softCap(addition,.05,.07962);
        const double factor=peak>0 ? softCap(boosted,.40,.63)/peak : 1;
        out[0][i]=static_cast<float>(left*factor);
        out[1][i]=static_cast<float>(right*factor);
    }
}
}

extern "C" __declspec(dllexport) Effect* VSTPluginMain(Dispatch) {
    auto* m=new(std::nothrow) Master;
    if(!m) return nullptr;
    auto& e=m->effect;
    e.object=m; e.dispatch=dispatch; e.set=set; e.get=get;
    e.replace=process; e.process=process;
    return &e;
}
