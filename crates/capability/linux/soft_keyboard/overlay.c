// INPUT: a copy of the engine's visible cells and already masked preview.
// OUTPUT: a bounded RGBA/BGRA surface, repainted only on changes.
// POS: native bitmap adapter for the shared hand-held keyboard.
#include "overlay.h"
#include "glyphs.h"
#include <pthread.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
struct canvas {uint8_t *p;unsigned w,h;int bgra;};
#ifdef PORTKIT_KEYBOARD_FONT
#include "font.h"
static pthread_mutex_t paint_lock=PTHREAD_MUTEX_INITIALIZER;
static void release_font(void){
    pthread_mutex_lock(&paint_lock);
    close_font();
    pthread_mutex_unlock(&paint_lock);
}
#else
static void release_font(void){}
#endif

_Static_assert(sizeof(struct keyboard_frame)==91,"KeyboardFrame ABI");
static pthread_mutex_t lock=PTHREAD_MUTEX_INITIALIZER;
static struct keyboard_frame current;
static atomic_int visible;
static int available,dirty;

void portkit_keyboard_ready(int ready){
    pthread_mutex_lock(&lock);
    available=ready;
    if(!ready)release_font();
    if(!ready){atomic_store(&visible,0);memset(&current,0,sizeof current);}
    pthread_mutex_unlock(&lock);
}
int portkit_keyboard_set(const struct keyboard_frame *frame){
    pthread_mutex_lock(&lock);
    int ok=available;
    if(frame && ok)current=*frame;
    else {memset(&current,0,sizeof current);release_font();}
    dirty=1;
    atomic_store(&visible,frame && ok);
    pthread_mutex_unlock(&lock);
    return ok;
}
int portkit_keyboard_visible(void){return atomic_load(&visible);}
int portkit_keyboard_rect(unsigned w,unsigned h,DmLinuxHudRect *r){
    int mode=portkit_keyboard_visible();
    if(!mode||w<160||h<100)return 0;
    r->width=w>1280?1280:w;
    if(r->width>h*16/9)r->width=h*16/9;
    r->height=r->width*9/16;
    r->x=(w-r->width)/2;r->y=(h-r->height)/2;
    return 1;
}
static void box(struct canvas c,unsigned x,unsigned y,unsigned w,unsigned h,unsigned rgb){
    for(unsigned j=y;j<c.h&&j<y+h;j++)for(unsigned i=x;i<c.w&&i<x+w;i++){
        uint8_t *p=c.p+(j*c.w+i)*4;
        p[c.bgra?2:0]=rgb>>16;p[1]=rgb>>8;p[c.bgra?0:2]=rgb;p[3]=255;
    }
}
static void label(struct canvas c,unsigned x,unsigned y,unsigned w,unsigned h,const char *s,unsigned scale,unsigned rgb){
    unsigned n=(unsigned)strlen(s);
    if(!n)return;
#ifdef PORTKIT_KEYBOARD_FONT
    unsigned px=n==1?h*3/5:h*2/5;
    if(n>12)px=h*9/20;
    if(smooth_label(c,x,y,w,h,s,px,rgb))return;
#endif
    // Center visible ink as a group, preserving the baseline within strings.
    unsigned left=n*6,right=0,top=7,bottom=0;
    for(unsigned k=0;k<n;k++){
        uint8_t special[7];
        const uint8_t *rows=keyboard_glyph((unsigned char)s[k],special);
        for(unsigned j=0;j<7;j++)for(unsigned i=0;i<5;i++){
            if(!(rows[j]&(1u<<(4-i))))continue;
            unsigned col=k*6+i;
            if(col<left)left=col;
            if(col>=right)right=col+1;
            if(j<top)top=j;
            if(j>=bottom)bottom=j+1;
        }
    }
    if(!right)return;
    unsigned width=right-left,height=bottom-top;
    while(scale>1&&(width*scale>w||height*scale>h))scale--;
    if(width*scale>w||height*scale>h)return;
    x+=(w-width*scale)/2;y+=(h-height*scale)/2;
    for(unsigned k=0;k<n;k++){
        uint8_t special[7];
        const uint8_t *rows=keyboard_glyph((unsigned char)s[k],special);
        for(unsigned j=0;j<7;j++)for(unsigned i=0;i<5;i++)
            if(rows[j]&(1u<<(4-i)))box(c,x+(k*6+i-left)*scale,y+(j-top)*scale,scale,scale,rgb);
    }
}
// Use shared rounded edges so fractional pixels never accumulate at the end.
static unsigned edge(unsigned span,unsigned index,unsigned count){
    return (span*index+count/2)/count;
}
int portkit_keyboard_paint(uint8_t *pixels,unsigned w,unsigned h,int bgra,int force){
    pthread_mutex_lock(&lock);
    if(!atomic_load(&visible)){pthread_mutex_unlock(&lock);return -1;}
    if(!dirty&&!force){pthread_mutex_unlock(&lock);return 0;}
    struct keyboard_frame f=current;dirty=0;
#ifdef PORTKIT_KEYBOARD_FONT
    pthread_mutex_lock(&paint_lock);
#endif
    pthread_mutex_unlock(&lock);
    struct canvas c={pixels,w,h,bgra};
    if(w<16||h<16)return 0;
    const unsigned ink=0x16332f,accent=0x096c60,paper=0xfafffd,mint=0xdbeae4;
    unsigned pad=w/60,inner=w-2*pad,small=(w+100)/215,large=(h+40)/84;
    unsigned controls=(w+100)/310;
    if(!small)small=1;
    if(!controls)controls=1;
    if(!large)large=1;
    if(inner<6*small)return 0;
    unsigned cols=10,top=h/4,area=h-top-pad,grid=edge(area,4,5);
    box(c,0,0,w,h,0xe8f1ec);
    const char *hint="HOLD L2 123   R2 SHIFT   SELECT SHOW/HIDE   B BACK";
    if(w<320)hint="L2 123   R2 ABC   B BACK";
    label(c,pad,0,inner,h/10,hint,controls,accent);
    box(c,pad,h/10,inner,h/8,paper);
    char line[42]={0};
    unsigned count=0;
    while(count<40&&f.preview[count])count++;
    unsigned max=inner/(6*small)-1;
    if(max>40)max=40;
    unsigned n=count>max?max:count;
    memcpy(line,f.preview+count-n,n);line[n]='|';
    label(c,pad,h/10,inner,h/8,line,small,ink);
    box(c,pad,top,inner,grid,paper);
    if(f.page==2){
        unsigned split=edge(inner,3,cols);
        box(c,pad,top,split,grid,0xedf7f2);
        box(c,pad+split,top+1,1,grid-2,0xc3dbd1);
    }else box(c,pad+2,top+edge(area,1,5)-1,inner-4,1,mint);
    for(unsigned i=0;i<4*cols;i++){
        unsigned col=i%cols,line_no=i/cols;
        unsigned x=pad+edge(inner,col,cols),y=top+edge(area,line_no,5);
        unsigned width=pad+edge(inner,col+1,cols)-x,row=top+edge(area,line_no+1,5)-y;
        int selected=i==f.focus;
        if(selected)box(c,x+1,y+1,width-2,row-2,accent);
        char ch[]={(char)f.cells[i],0};
        label(c,x,y,width,row,ch,large,selected?paper:ink);
    }
    {
        const char *actions[]={"L1 Aa",f.page==2?"R1 ABC":"R1 #+=",f.undo?"Y UNDO":"Y CLEAR","SPACE","X DEL","START OK"};
        const char *shortcuts[]={"Aa",f.page==2?"ABC":"#+=",f.undo?"UNDO":"CLR","SP","DEL","OK"};
        for(unsigned i=0;i<6;i++){
            unsigned x=pad+edge(inner+1,f.edges[i],20),y=top+grid,row=area-grid;
            unsigned next=pad+edge(inner+1,f.edges[i+1],20);
            if(next<=x+1)continue;
            unsigned width=next-x-1;
            int selected=f.focus==40+i;
            box(c,x,y,width,row,selected?accent:mint);
            label(c,x,y,width,row,strlen(actions[i])*6+2<=width?actions[i]:shortcuts[i],controls,selected?paper:ink);
        }
    }
#ifdef PORTKIT_KEYBOARD_FONT
    pthread_mutex_unlock(&paint_lock);
#endif
    return 1;
}
