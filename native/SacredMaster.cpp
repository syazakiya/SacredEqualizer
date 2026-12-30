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
    int id=0x53634D31, version=1000;
    Process replace;
    void* doubles=nullptr;
    char padding[56]{};
};
static_assert(sizeof(Effect)==192 && offsetof(Effect,replace)==120);

struct Master {
    Effect effect{};
    std::atomic<float> drive{0};
    double rate=48000, step=1, release=0;
    double gain=1, envelope=0;
    int hold=0, quiet=0;
    void configure(double hz) {
        rate=std::isfinite(hz) && hz>=8000 && hz<=768000 ? hz:48000;
        // At most 12 dB of gain increase per second of audible input.
        step=std::pow(10.0,12.0/(20*rate));
        release=std::exp(-1.0/(.22*rate));
    }
};
static_assert(std::atomic<float>::is_always_lock_free);
Master& state(Effect* e) { return *static_cast<Master*>(e->object); }
void set(Effect* e,int i,float value) {
    if(i==0) state(e).drive.store(std::isfinite(value)?std::clamp(value,0.f,1.f):0.f);
}
float get(Effect* e,int i) { return i==0?state(e).drive.load():0.f; }
intptr_t dispatch(Effect* e,int op,int index,intptr_t value,void* ptr,float opt) {
    auto& m=state(e);
    auto text=[ptr](const char* s) { if(!ptr) return 0; std::memcpy(ptr,s,std::strlen(s)+1); return 1; };
    switch(op) {
        case 0: return 1; // open
        case 1: delete &m; return 1;
        case 5: return text("Master");
        case 6: return text("dB");
        case 8: return index==0?text("Drive"):0;
        case 10: m.configure(opt); return 1;
        case 12: if(value) { m.gain=1; m.envelope=0; m.hold=m.quiet=0; } return 1;
        case 26: return index==0;
        case 35: return 1; // effect
        case 45: case 48: return text("Sacred Master");
        case 47: return text("Sacred Equalizer");
        case 49: return 1000;
        case 58: return 2400;
        default: return 0;
    }
}

// No locks, allocations or system calls on the audio thread. The same gain
// applies to both channels, including when a transient is on only one side.
void process(Effect* e,float** in,float** out,int count) {
    if(!in || !out || !in[0] || !in[1] || !out[0] || !out[1]) return;
    auto& m=state(e);
    const double target=std::pow(10.0,2.4*get(e,0));
    constexpr double knee=.5, ceiling=.79, span=ceiling-knee;
    const int holdSamples=static_cast<int>(m.rate*.025);
    const int silenceSamples=static_cast<int>(m.rate*.5);
    for(int i=0;i<count;++i) {
        const double left=std::isfinite(in[0][i])?in[0][i]:0;
        const double right=std::isfinite(in[1][i])?in[1][i]:0;
        const double peak=std::max(std::abs(left),std::abs(right));
        if(peak>.00003) {
            m.quiet=0;
            m.gain=std::min(target,m.gain*m.step);
        } else {
            if(m.quiet<silenceSamples) ++m.quiet;
            m.gain=m.quiet>=silenceSamples?1:std::min(target,m.gain);
        }
        const double driven=peak*m.gain;
        if(m.hold>0) --m.hold;
        else m.envelope*=m.release;
        if(driven>=m.envelope) { m.envelope=driven; m.hold=holdSamples; }
        double factor=m.gain;
        if(m.envelope>knee) {
            const double above=m.envelope-knee;
            const double limited=knee+span*above/(span+above);
            factor*=limited/m.envelope;
        }
        out[0][i]=static_cast<float>(left*factor);
        out[1][i]=static_cast<float>(right*factor);
    }
}
}

extern "C" __declspec(dllexport) Effect* VSTPluginMain(Dispatch) {
    auto* m=new(std::nothrow) Master;
    if(!m) return nullptr;
    m->configure(48000);
    auto& e=m->effect;
    e.object=m; e.dispatch=dispatch; e.set=set; e.get=get;
    e.replace=process; e.process=process;
    return &e;
}
