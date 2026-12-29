#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
typedef struct Store Store;
extern Store *pc_open(const char *, const void *);
extern void pc_close(Store *);
extern int pc_status(Store *);
extern size_t pc_count(Store *);
extern const void *pc_get(Store *, size_t, size_t *, bool *);
extern const void *pc_text(Store *, size_t, size_t *);
extern bool pc_put(Store *, bool, const void *, size_t);
extern bool pc_clear(Store *);
extern bool pc_delete(Store *, size_t);

int main(void) {
    char temp[]="/tmp/pc-bridge-XXXXXX",path[130],text[32];
    assert(mkdtemp(temp));
    snprintf(path,sizeof(path),"%s/History.sealed",temp);
    uint8_t key[32]={4,3,2,1}, wrong[32]={7};
    Store *s=pc_open(path,key);
    assert(pc_status(s)==0 && pc_count(s)==0);
    assert(!pc_put(s,false,NULL,1) && !pc_put(s,false,"",0));
    for (int i=1;i<=515;i++) {
        snprintf(text,sizeof(text),"text-%d",i);
        assert(pc_put(s,false,text,strlen(text)));
    }
    const unsigned char png[]="\x89PNG\r\n\x1a\nsample";
    assert(pc_put(s,true,png,sizeof png));
    assert(pc_count(s)==516);
    pc_close(s);
    s=pc_open(path,key);
    assert(pc_status(s)==0 && pc_count(s)==516);
    size_t size=0;
    bool img=false;
    assert(!pc_text(s,0,&size)&&size==0);
    const void *p=pc_get(s,0,&size,&img);
    assert(p&&img&&size==sizeof png&&!memcmp(p,png,size));
    p=pc_text(s,515,&size);
    assert(p && size==6 && !memcmp(p,"text-1",size));
    assert(pc_put(s,false,"text-1",6));
    assert(!pc_put(s,false,"text-1",6));
    assert(pc_delete(s,1)&&pc_count(s)==515);
    assert(!pc_delete(s,515)&&!pc_get(s,515,&size,&img)&&!size);
    pc_close(s);
    for(int i=0;i<2;++i){
        s=pc_open(path,i?NULL:wrong);
        assert(pc_status(s)==1 && pc_count(s)==0);
        assert(pc_put(s,false,"unsaved",7));assert(pc_clear(s));pc_close(s);
    }
    s=pc_open(path,key);
    assert(pc_status(s)==0 && pc_count(s)==515);
    p=pc_get(s,0,&size,&img);assert(p&&!img&&size==6&&!memcmp(p,"text-1",size));
    assert(pc_clear(s));pc_close(s);
    s=pc_open(path,key);
    assert(pc_count(s)==0&&pc_status(s)==0);pc_close(s);
    assert(!unlink(path)&&!rmdir(temp));
    puts("C bridge passed: 516 entries, image access, promotion, delete, fallback and clear");
}
