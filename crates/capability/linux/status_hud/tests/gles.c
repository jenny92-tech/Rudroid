// INPUT: EGL_PLATFORM=surfaceless with Mesa ES3
// OUTPUT: Validates cached compositing, clipping and guest state
// POS: Run independently of any game or window manager
#define _POSIX_C_SOURCE 200809L
#include "gles.h"
#ifdef PORTKIT_KEYBOARD
#include "overlay.h"
#endif
#include <EGL/egl.h>
#include <GLES3/gl3.h>
#include <assert.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
static int resolves,uploads,blits;
static void upload(GLenum target, GLint level, GLint x, GLint y, GLsizei w, GLsizei h,
                   GLenum format, GLenum type, const void *pixels) {
    uploads++;
    glTexSubImage2D(target,level,x,y,w,h,format,type,pixels);
}
static void blit(GLint a, GLint b, GLint c, GLint d, GLint e, GLint f, GLint g, GLint h,
                 GLbitfield mask, GLenum filter) {
    blits++;
    glBlitFramebuffer(a,b,c,d,e,f,g,h,mask,filter);
}
static void *resolve(const char *name) {
    resolves++;
    if (!strcmp(name,"glTexSubImage2D")) return upload;
    if (!strcmp(name,"glBlitFramebuffer")) return blit;
    return (void *)eglGetProcAddress(name);
}
static void expect(GLenum key, GLint value) {
    GLint actual;
    glGetIntegerv(key,&actual);
    assert(actual==value);
}
int main(void) {
    setenv("PORTKIT_PERF_OVERLAY","0",1);
#ifndef PORTKIT_KEYBOARD
    assert(!portkit_gles_init(resolve) && !resolves);
#endif
    EGLDisplay d=eglGetDisplay(EGL_DEFAULT_DISPLAY);
    assert(eglInitialize(d,NULL,NULL));
    EGLConfig config;
    EGLint n, attrs[]={EGL_SURFACE_TYPE,EGL_PBUFFER_BIT,EGL_RENDERABLE_TYPE,EGL_OPENGL_ES3_BIT,
                      EGL_RED_SIZE,8,EGL_GREEN_SIZE,8,EGL_BLUE_SIZE,8,EGL_ALPHA_SIZE,8,EGL_NONE};
    assert(eglChooseConfig(d,attrs,&config,1,&n) && n);
    EGLint size[]={EGL_WIDTH,640,EGL_HEIGHT,480,EGL_NONE};
    EGLSurface s=eglCreatePbufferSurface(d,config,size);
    EGLint version[]={EGL_CONTEXT_CLIENT_VERSION,3,EGL_NONE};
    EGLContext c=eglCreateContext(d,config,EGL_NO_CONTEXT,version);
    assert(eglMakeCurrent(d,s,s,c));
#ifdef PORTKIT_KEYBOARD
    assert(portkit_gles_init(resolve));
    struct keyboard_frame frame={.edges={0,3,6,10,13,16,20},
        .cells="1234567890qwertyuiopasdfghjkl-zxcvbnm_.@"};
    portkit_gles_draw(640,480,0,1);assert(!blits);
    assert(portkit_keyboard_set(&frame));
    for(int i=0;i<10;i++)portkit_gles_draw(640,480,i,1);
    assert(blits==10 && !uploads);
    GLubyte key[4];
    glReadPixels(14,324,1,1,GL_RGBA,GL_UNSIGNED_BYTE,key);
    assert(key[0]==9 && key[1]==108);
#ifdef PORTKIT_KEYBOARD_FONT
    // The inside of the first key contains only the caption and accent.
    // Exercise font availability separately from the required bitmap fallback.
    GLubyte cell[48*40*4];
    glReadPixels(17,285,48,40,GL_RGBA,GL_UNSIGNED_BYTE,cell);
    int ink=0,antialias=0;
    for(unsigned i=0;i<sizeof cell;i+=4){
        ink|=cell[i]>9;
        antialias|=cell[i]>9 && cell[i]<250;
    }
    assert(ink);
    assert(antialias==(getenv("EXPECT_SMOOTH_FONT")!=NULL));
#endif
    frame.focus=12;assert(portkit_keyboard_set(&frame));
    portkit_gles_draw(640,480,11,1);
    assert(uploads==1);
    assert(portkit_keyboard_set(NULL));
    portkit_gles_draw(640,480,12,1);
    assert(blits==11 && glGetError()==GL_NO_ERROR);
    blits=uploads=0;
#endif
    setenv("PORTKIT_PERF_OVERLAY","1",1);
    assert(portkit_gles_init(resolve));
    glClearColor(1,0,0,1);
    glClear(GL_COLOR_BUFFER_BIT);
    GLuint fb[2],buffer,texture;
    glGenFramebuffers(2,fb);
    glBindFramebuffer(GL_READ_FRAMEBUFFER,fb[0]);
    glBindFramebuffer(GL_DRAW_FRAMEBUFFER,fb[1]);
    glGenBuffers(1,&buffer);
    glBindBuffer(GL_PIXEL_UNPACK_BUFFER,buffer);
    glGenTextures(1,&texture);
    glBindTexture(GL_TEXTURE_2D,texture);
    glPixelStorei(GL_UNPACK_ROW_LENGTH,100);
    glEnable(GL_SCISSOR_TEST);
    glScissor(0,0,1,1);
    for (int i=0;i<10;i++) portkit_gles_draw(640,480,i,0);
    assert(glGetError()==GL_NO_ERROR && glIsEnabled(GL_SCISSOR_TEST));
    expect(GL_READ_FRAMEBUFFER_BINDING,fb[0]);
    expect(GL_DRAW_FRAMEBUFFER_BINDING,fb[1]);
    expect(GL_UNPACK_ROW_LENGTH,100);
    expect(GL_PIXEL_UNPACK_BUFFER_BINDING,buffer);
    expect(GL_TEXTURE_BINDING_2D,texture);
    glBindFramebuffer(GL_FRAMEBUFFER,0);
    glDisable(GL_SCISSOR_TEST);
    portkit_gles_draw(640,480,10,1);
    GLubyte p[4];
    glReadPixels(0,479,1,1,GL_RGBA,GL_UNSIGNED_BYTE,p);
    assert(p[0]==16 && p[1]==16);
    glReadPixels(0,0,1,1,GL_RGBA,GL_UNSIGNED_BYTE,p);
    assert(p[0]==255 && !p[1]);
    assert(blits==11 && !uploads && glGetError()==GL_NO_ERROR);
#ifdef PORTKIT_KEYBOARD
    frame.page=2;memcpy(frame.cells,"123!@$%^&+456()[]{}|",20);
    assert(portkit_keyboard_set(&frame));
    portkit_gles_draw(640,480,12,1);
    assert(portkit_keyboard_set(NULL));
    portkit_gles_draw(640,480,13,1);
    glReadPixels(0,479,1,1,GL_RGBA,GL_UNSIGNED_BYTE,p);
    assert(p[0]==16 && p[1]==16 && glGetError()==GL_NO_ERROR);
#endif
    puts("GLES state, pixels and cache OK");
    eglMakeCurrent(d,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT);
    eglDestroyContext(d,c);
    eglDestroySurface(d,s);
    eglTerminate(d);
}
