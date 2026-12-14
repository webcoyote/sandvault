// usage: probe mach NAME... | op OPERATION FILTER NAME | path OPERATION PATH | ops
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <errno.h>
#include <stdlib.h>
#include <mach/mach.h>
#include <servers/bootstrap.h>
#include <sys/socket.h>
#include <sys/un.h>
extern int sandbox_check(pid_t pid, const char *op, int type, ...);
#define F_PATH 1
#define F_GLOBAL 2
#define F_LOCAL 3
#define F_PREF 6
#define F_NOTIF 9
#define NOREP 0x40000000
static int chk(const char*op,int f,const char*n){ return f? sandbox_check(getpid(),op,f|NOREP,n):sandbox_check(getpid(),op,NOREP);}
int main(int c,char**v){
  if(c<2)return 2;
  if(!strcmp(v[1],"mach")){
    for(int i=2;i<c;i++){
      int a=chk("mach-lookup",F_GLOBAL,v[i]);
      mach_port_t p=MACH_PORT_NULL; kern_return_t kr=bootstrap_look_up(bootstrap_port,v[i],&p);
      printf("%s\tcheck=%d\tlookup=%d\t%s\n",v[i],a,kr,kr==0?"REGISTERED+ALLOWED":kr==1100?"REFUSED":kr==1102?"unknown":"other");
    }
  } else if(!strcmp(v[1],"op")){ // op OPERATION FILTER NAME
    printf("%s %s %s -> %d\n",v[2],v[3],v[4],chk(v[2],atoi(v[3]),v[4]));
  } else if(!strcmp(v[1],"path")){ // path OPERATION PATH
    printf("%s\t%s\t%d\n",v[2],v[3],chk(v[2],F_PATH,v[3]));
  } else if(!strcmp(v[1],"sock")){ // real connect
    struct sockaddr_un a={0}; a.sun_family=AF_UNIX; strncpy(a.sun_path,v[2],sizeof a.sun_path-1);
    int s=socket(AF_UNIX,SOCK_STREAM,0); int r=connect(s,(void*)&a,sizeof a);
    printf("connect\t%s\t%s\n",v[2],r==0?"OK":strerror(errno));
  }
}
