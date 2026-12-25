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
extern bool pc_put(Store *, bool, const void *, size_t);
extern void pc_clear(Store *);
extern void pc_delete(Store *, size_t);
int main(void) {
  char temp[]="/tmp/pc-bridge-XXXXXX",path[130],text[32];
  assert(mkdtemp(temp));
  snprintf(path,sizeof(path),"%s/History.sealed",temp);
  uint8_t key[32]={4,3,2,1};
  Store *s=pc_open(path,key);
  assert(pc_status(s)==0 && pc_count(s)==0);
  for(int i=1;i<=31;i++){
    snprintf(text,sizeof(text),"text-%d",i);
    assert(pc_put(s,false,text,strlen(text)));
  }
  assert(pc_count(s)==30);
  pc_close(s);
  s=pc_open(path,key);
  assert(pc_status(s)==0 && pc_count(s)==30);
  size_t size=0;bool img=true;
  const void *p=pc_get(s,29,&size,&img);
  assert(p && !img && size==6 && memcmp(p,"text-2",6)==0);
  assert(pc_put(s,false,"text-2",6));
  assert(!pc_put(s,false,"text-2",6));
  pc_delete(s,1);assert(pc_count(s)==29 && pc_get(s,29,&size,&img)==NULL);
  pc_close(s);
  s=pc_open(path,NULL);assert(pc_status(s)==1 && pc_count(s)==0);
  pc_clear(s);pc_close(s);
  s=pc_open(path,key);
  assert(pc_status(s)==0 && pc_count(s)==29);
  pc_clear(s);pc_close(s);
  assert(access(path,F_OK)!=0 && rmdir(temp)==0);
  puts("Native bridge integration passed");
}
