// Private to the native keyboard painter. Only open the launcher's font when
// text entry actually happens. No new mandatory shared library on the device.
#include <limits.h>
#include <dlfcn.h>
#include <ft2build.h>
#include FT_FREETYPE_H

#define FONT_API(X) X(FT_Init_FreeType) X(FT_New_Face) X(FT_Set_Pixel_Sizes) \
                    X(FT_Load_Char) X(FT_Done_Face) X(FT_Done_FreeType)
#define DECLARE(name) __typeof__(&name) name;
static struct {
    FONT_API(DECLARE)
    void *handle;
    FT_Library library;
    FT_Face face;
    unsigned size;
    int tried;
} font;
#undef DECLARE

static void close_font(void){
    if(font.face)font.FT_Done_Face(font.face);
    if(font.library)font.FT_Done_FreeType(font.library);
    if(font.handle)dlclose(font.handle);
    memset(&font,0,sizeof font);
}

static int open_font(void){
    if(font.tried)return font.face!=NULL;
    font.tried=1;
    const char *path=getenv("PORTKIT_FONT_PATH");
    if(!path||!*path)return 0;
    font.handle=dlopen("libfreetype.so.6",RTLD_LOCAL|RTLD_NOW);
    if(!font.handle)return 0;
#define LOAD(name) if(!(font.name=dlsym(font.handle,#name)))goto fail;
    FONT_API(LOAD)
#undef LOAD
    if(!font.FT_Init_FreeType(&font.library) &&
       !font.FT_New_Face(font.library,path,0,&font.face))return 1;
fail:
    close_font();
    font.tried=1;
    return 0;
}
#undef FONT_API

// The render thread owns the face. Measure ink before blending so even narrow
// keys and descending punctuation stay inside their own cell.
static int smooth_label(struct canvas c,unsigned x,unsigned y,unsigned w,unsigned h,
                        const char *s,unsigned px,unsigned rgb){
    if(!open_font())return 0;
    FT_Face face=font.face;
    for(;px>=7;px--){
        if(px!=font.size && font.FT_Set_Pixel_Sizes(face,0,px))return 0;
        font.size=px;
        int l=INT_MAX,r=INT_MIN,t=INT_MAX,b=INT_MIN,pen=0;
        for(const unsigned char *p=(const unsigned char*)s;*p;p++){
            if(font.FT_Load_Char(face,*p,FT_LOAD_RENDER))return 0;
            FT_GlyphSlot g=face->glyph;
            if(g->bitmap.width && g->bitmap.pixel_mode!=FT_PIXEL_MODE_GRAY)return 0;
            if(g->bitmap.width){
                int left=pen+g->bitmap_left,right=left+(int)g->bitmap.width;
                int top=-g->bitmap_top,bottom=top+(int)g->bitmap.rows;
                if(left<l)l=left;
                if(right>r)r=right;
                if(top<t)t=top;
                if(bottom>b)b=bottom;
            }
            pen+=g->advance.x>>6;
        }
        if(l==INT_MAX)return 1;
        if(r-l>(int)w-2||b-t>(int)h-2)continue;
        pen=(int)x+((int)w-r+l)/2-l;
        int base=(int)y+((int)h-b+t)/2-t;
        for(const unsigned char *p=(const unsigned char*)s;*p;p++){
            if(font.FT_Load_Char(face,*p,FT_LOAD_RENDER))return 1;
            FT_GlyphSlot g=face->glyph;
            if(!g->bitmap.buffer){pen+=g->advance.x>>6;continue;}
            int pitch=g->bitmap.pitch;
            for(int j=0;j<(int)g->bitmap.rows;j++){
                const uint8_t *row=pitch>=0 ? g->bitmap.buffer+(size_t)j*(size_t)pitch
                                            : g->bitmap.buffer+(size_t)(g->bitmap.rows-1-j)*(size_t)(-pitch);
                for(int i=0;i<(int)g->bitmap.width;i++){
                    unsigned u=pen+g->bitmap_left+i,v=base-g->bitmap_top+j;
                    if(u>=c.w||v>=c.h)continue;
                    unsigned a=row[i];
                    uint8_t *dst=c.p+4*(v*c.w+u);
                    for(int k=0;k<3;k++){
                        unsigned color=(rgb>>(8*(c.bgra?k:2-k)))&255;
                        dst[k]=(color*a+dst[k]*(255-a)+127)/255;
                    }
                }
            }
            pen+=g->advance.x>>6;
        }
        return 1;
    }
    return 0;
}
