#include <cassert>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <limits>

// Exercise the built DLL as a host. No audio endpoint or APO profile is opened.
struct Plugin {
    int magic;
    intptr_t (*dispatch)(Plugin*,int,int,intptr_t,void*,float);
    void* legacy;
    void (*set)(Plugin*,int,float);
    float (*get)(Plugin*,int);
    int programs,params,inputs,outputs,flags;
    intptr_t reserved[2];
    int delay,quality[2];
    float ratio;
    void *object,*host;
    int uid,version;
    void (*render)(Plugin*,float**,float**,int);
};
extern "C" __declspec(dllimport) Plugin* VSTPluginMain(void*);

// Simulated bass notes with short drum hits and a quieter midrange part.
static double music(int db,bool dense=false) {
    Plugin* p=VSTPluginMain(nullptr);
    p->dispatch(p,0,0,0,nullptr,0);
    p->dispatch(p,10,0,0,nullptr,48000);
    p->set(p,0,db/48.f);
    p->dispatch(p,12,0,1,nullptr,0);
    double energy=0, dry=0;
    float left[240],right[240]; float* channels[]={left,right};
    for(int block=0;block<1200;block++) {
        for(int i=0;i<240;i++) {
            double t=(block*240+i)/48000.;
            double kick=.73*std::exp(-26*std::fmod(t,.25));
            const double track=(.12+kick)*std::sin(6.283185307*64*t)+.035*std::sin(6.283185307*830*t);
            left[i]=right[i]=static_cast<float>(dense?.77*std::tanh(9*track):track);
            if(block>=1000) dry+=left[i]*left[i];
        }
        p->render(p,channels,channels,240);
        for(float sample:left) {
            assert(std::isfinite(sample) && std::abs(sample)<=.790001f);
            if(block>=1000) energy+=sample*sample;
        }
    }
    p->dispatch(p,1,0,0,nullptr,0);
    return 10*std::log10(energy/dry);
}

int main() {
    const int rates[]={44100,48000,96000,192000};
    const int gains[]={0,1,3,6,12,24,48};
    double previous=0, previousDense=0;
    for(int db:gains) {
        if(db==0) continue; // At 0 dB APO bypasses the module entirely.
        const double measured=music(db);
        const double compressed=music(db,true);
        std::printf("Master %d: music RMS %+.3f dB, compressed %+.3f dB\n",db,measured,compressed);
        assert(std::isfinite(compressed) && compressed<3 && compressed>-3);
        assert(compressed>previousDense);
        if(db==48) assert(compressed>previousDense+.5);
        previousDense=compressed;
        if(db>=3) assert(measured>previous+.5);
        if(db==24) assert(measured>5);
        previous=measured;
    }
    for(int rate:rates) for(int db:gains) {
        Plugin* p=VSTPluginMain(nullptr);
        assert(p && p->magic==0x56737450 && p->inputs==2 && p->outputs==2 && (p->flags&16) && p->params==1);
        p->host=p;
        p->dispatch(p,0,0,0,nullptr,0);
        p->dispatch(p,10,0,0,nullptr,static_cast<float>(rate));
        p->dispatch(p,11,0,256,nullptr,0);
        char name[8]={};
        p->dispatch(p,8,0,0,name,0);
        assert(!strcmp(name,"Drive") && p->get(p,0)==0);
        p->set(p,0,db/48.f);
        p->dispatch(p,12,0,1,nullptr,0);
        p->dispatch(p,71,0,0,nullptr,0);
        float left[256]={},right[256]={},a[256],b[256];
        float* in[]={left,right}; float* out[]={a,b};
        for(int i=0;i<4000;i++) p->render(p,in,out,256);
        assert(a[255]==0 && b[255]==0);
        for(int i=0;i<256;i++) { left[i]=.001f; right[i]=-.00025f; }
        for(int i=0;i<5*rate;i+=256) {
            p->render(p,in,out,256);
            if(i==0) assert(a[0]<.001001f);
            assert(std::abs(a[255]+4*b[255])<1e-6);
        }
        double measured=20*std::log10(a[255]/.001);
        assert(std::abs(measured-db)<.001);
        if(db==0) {
            left[0]=1; right[0]=-.99f;
            p->render(p,in,out,1);
            assert(a[0]==left[0] && b[0]==right[0]);
            p->dispatch(p,1,0,0,nullptr,0);
            continue;
        }
        left[0]=1; right[0]=-.25f;
        left[1]=std::numeric_limits<float>::infinity(); right[2]=std::numeric_limits<float>::quiet_NaN();
        left[3]=std::numeric_limits<float>::max();
        p->render(p,in,in,256);
        assert(std::abs(left[0]+4*right[0])<1e-6 && left[1]==0 && right[2]==0);
        for(int i=0;i<256;i++) assert(std::abs(left[i])<=.790001f && std::abs(right[i])<=.790001f);
        if(rate==48000) std::printf("%d dB: quiet signal %+.3f dB, transient %.5f\n",db,measured,left[0]);
        std::memset(left,0,sizeof(left)); std::memset(right,0,sizeof(right));
        for(int i=0;i<3*rate;i+=256) p->render(p,in,out,256);
        left[0]=.001f;
        p->render(p,in,out,256);
        assert(a[0]<=.001001f && b[0]==0);
        if(db==48) {
            for(int i=0;i<256;i++) left[i]=.001f;
            for(int burst=0;burst<4;burst++) {
                for(int i=0;i<rate*.4;i+=256) p->render(p,in,out,256);
                if(burst==3) assert(a[255]>.007f);
                std::memset(left,0,sizeof(left));
                for(int i=0;i<rate*.6;i+=256) p->render(p,in,out,256);
                for(int i=0;i<256;i++) left[i]=.001f;
            }
            for(int i=0;i<256;i++) left[i]=.1f;
            for(int i=0;i<rate*5;i+=256) p->render(p,in,out,256);
            p->set(p,0,6/48.f);
            for(int i=0;i<rate*.05;i+=256) {
                p->render(p,in,out,256);
                for(float v:a) assert(v>.19f && v<=.790001f);
            }
            assert(std::abs(a[255]-.199526f)<.0001f);
            p->set(p,0,0);
            p->render(p,in,out,256);
            assert(a[0]==left[0]);
        }
        p->dispatch(p,72,0,0,nullptr,0);
        p->dispatch(p,12,0,0,nullptr,0);
        p->dispatch(p,1,0,0,nullptr,0);
    }
    std::puts("Native host, gain ramp, stereo peak ceiling and finite output tests passed");
}
