#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <assert.h>
static const char *so(void *p){ Dl_info i; assert(dladdr(p,&i));return i.dli_fname; }
int main(void){
 void *h=dlopen("libtc.so",RTLD_NOW|RTLD_LOCAL|RTLD_DEEPBIND);
 if(!h){fprintf(stderr,"%s\n",dlerror());return 1;}
 void *(*a)(size_t)=dlsym(h,"tc_malloc");
 void(*f)(void*)=dlsym(h,"tc_free");
 int(*own)(const void*)=dlsym(h,"MallocExtension_GetOwnership");
 void *l=dlopen("libc.so.6",RTLD_NOW|RTLD_LOCAL);
 void *(*g)(size_t)=dlsym(l,"malloc");void(*release)(void*)=dlsym(l,"free");
 assert(a&&f&&own&&l&&g&&release);
 void *x=a(128),*y=g(4096),*z=malloc(128);
 printf("global=%s tc=%s libc=%s ownership(tc,libc,global)=%d,%d,%d\n",so((void*)malloc),so((void*)a),so((void*)g),own(x),own(y),own(z));
 f(x);release(y);free(z);
}
