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
            assert(std::isfinite(sample) && std::abs(sample)<=.630001f);
            if(block>=1000) energy+=sample*sample;
        }
    }
    p->dispatch(p,1,0,0,nullptr,0);
    return 10*std::log10(energy/dry);
}

static void sweep() {
    auto* p=VSTPluginMain(nullptr);
    float l[1024],r[1024],a[1024],b[1024],last[1024]={};
    float* in[]={l,r}; float* out[]={a,b};
    for(int i=0;i<1024;++i) {
        l[i]=static_cast<float>(std::pow(10.,-7.+i/128.));
        r[i]=-.25f*l[i];
    }
    for(int db=0;db<=48;++db) {
        p->set(p,0,db/48.f);
        p->render(p,in,out,1024);
        for(int i=0;i<1024;++i) {
            assert(a[i]>=last[i] && a[i]<=.630001f && a[i]-l[i]<=.079621f);
            if(i>0) assert(a[i]>=a[i-1]);
            if(l[i]>=.08f) assert(a[i]<=l[i]*1.995263f);
            if(l[i]<=.00001f) assert(std::abs(20*std::log10(a[i]/l[i])-db)<.0001);
            if(l[i]<=.0001f) assert(a[i]<.0071f);
            if(db==0) {
                assert(a[i]<=l[i] && std::abs(b[i])<=std::abs(r[i]));
                if(l[i]<=.4f) assert(a[i]==l[i]);
            }
            assert(a[i]==-4*b[i]);
            last[i]=a[i];
        }
    }
    p->set(p,0,std::numeric_limits<float>::quiet_NaN());
    assert(p->get(p,0)==0);
    p->set(p,0,2.f); assert(p->get(p,0)==1);
    p->set(p,0,-1.f); assert(p->get(p,0)==0);
    p->dispatch(p,1,0,0,nullptr,0);
}

static void restart() {
    float l[257],r[257],a[257],b[257],expected[257];
    float* in[]={l,r}; float* out[]={a,b};
    for(int pass=0;pass<3;++pass) {
        auto* p=VSTPluginMain(nullptr);
        p->dispatch(p,10,0,0,nullptr,48000);
        p->set(p,0,1);
        p->dispatch(p,12,0,1,nullptr,0);
        for(int block=0;block<24000;++block) {
            if(block==1) p->dispatch(p,12,0,0,nullptr,0);
            if(block==1) p->dispatch(p,12,0,1,nullptr,0);
            for(int i=0;i<257;++i) {
                float sample=i%2?.0001f:-.09f;
                if(pass==1 && block<12000) sample=0;
                if(pass==2 && block<12000) sample=10;
                if(block>=12000 && block%17==0) sample=0;
                l[i]=sample; r[i]=-sample*.5f;
            }
            p->render(p,in,out,257);
            if(pass==0 && block==0) std::memcpy(expected,a,sizeof(a));
            if(l[0]==0) { for(float v:a) assert(v==0); }
            else if(l[0]==10) { for(float v:a) assert(v<=.630001f); }
            else assert(!std::memcmp(a,expected,sizeof(a)));
        }
        p->dispatch(p,1,0,0,nullptr,0);
    }
}

static void resetAfterOverload() {
    auto* p=VSTPluginMain(nullptr);
    float l[480],r[480],a[480],b[480];
    float* in[]={l,r}; float* out[]={a,b};
    for(int i=0;i<480;++i) { l[i]=.9f; r[i]=-.225f; }
    p->set(p,0,1);
    for(int i=0;i<600;++i) p->render(p,in,out,480);
    const float before=a[479];
    p->set(p,0,0);
    p->render(p,in,out,480);
    const float unity=a[0];
    assert(unity<=before && unity>.5f);
    for(int i=0;i<500;++i) {
        p->render(p,in,out,480);
        for(float v:a) assert(v==unity);
    }
    // Bound added harmonics on a -20 dBFS 1 kHz tone at maximum drive.
    p->set(p,0,1);
    for(int i=0;i<480;++i) l[i]=r[i]=static_cast<float>(.1*std::sin(6.283185307179586*i/48));
    p->render(p,in,out,480);
    double fundamental=0, energy=0;
    for(int i=0;i<480;++i) { fundamental+=a[i]*std::sin(6.283185307179586*i/48); energy+=a[i]*a[i]; }
    double signal=fundamental*fundamental/240;
    assert(signal>2.4 && std::abs(energy-signal)<.03*.03*signal);
    p->dispatch(p,1,0,0,nullptr,0);
}

int main() {
    sweep(); restart(); resetAfterOverload();
    const int rates[]={44100,48000,96000,192000};
    const int gains[]={0,1,3,6,12,24,48};
    double previous=-100, previousDense=-100;
    for(int db:gains) {
        const double measured=music(db);
        const double compressed=music(db,true);
        std::printf("Master %d: music RMS %+.3f dB, compressed %+.3f dB\n",db,measured,compressed);
        assert(std::isfinite(compressed) && compressed<3 && compressed>-8);
        assert(compressed>=previousDense && measured>=previous);
        previousDense=compressed;
        if(db==48) assert(measured>0);
        previous=measured;
    }
    for(int rate:rates) for(int db:gains) {
        Plugin* p=VSTPluginMain(nullptr);
        assert(p && p->magic==0x56737450 && p->inputs==2 && p->outputs==2 && (p->flags&16) && p->params==1);
        assert(p->uid==0x53634D34 && p->version==4000 && p->dispatch(p,49,0,0,nullptr,0)==4000);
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
        for(int i=0;i<256;i++) { left[i]=.00001f; right[i]=-.0000025f; }
        float first=0;
        for(int i=0;i<5*rate;i+=256) {
            p->render(p,in,out,256);
            if(i==0) first=a[0];
            for(float sample:a) assert(sample==first);
            assert(std::abs(a[255]+4*b[255])<1e-6);
        }
        double measured=20*std::log10(a[255]/.00001);
        assert(std::abs(measured-db)<.001);
        left[0]=1; right[0]=-.25f;
        left[1]=std::numeric_limits<float>::infinity(); right[2]=std::numeric_limits<float>::quiet_NaN();
        left[3]=std::numeric_limits<float>::max();
        p->render(p,in,in,256);
        assert(std::abs(left[0]+4*right[0])<1e-6 && left[1]==0 && right[2]==0);
        for(int i=0;i<256;i++) assert(std::abs(left[i])<=.630001f && std::abs(right[i])<=.630001f);
        if(rate==48000) std::printf("%d dB: quiet signal %+.3f dB, transient %.5f\n",db,measured,left[0]);
        std::memset(left,0,sizeof(left)); std::memset(right,0,sizeof(right));
        for(int i=0;i<3*rate;i+=256) p->render(p,in,out,256);
        left[0]=.00001f;
        p->render(p,in,out,256);
        assert(a[0]==first && b[0]==0);
        if(db==48) {
            p->set(p,0,6/48.f);
            for(int i=0;i<rate*.05;i+=256) {
                p->render(p,in,out,256);
                assert(std::abs(a[0]-.0000199526f)<1.e-9f);
            }
            p->set(p,0,0);
            p->render(p,in,out,256);
            assert(a[0]==left[0]);
        }
        p->dispatch(p,72,0,0,nullptr,0);
        p->dispatch(p,12,0,0,nullptr,0);
        p->dispatch(p,1,0,0,nullptr,0);
    }
    std::puts("V4: 49 levels, 4 rates, no creep after sustained input, silence, overload, suspend or recreation; stereo and peak checks passed");
}
