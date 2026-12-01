#define _DEFAULT_SOURCE
#include <sys/types.h>
#include <sys/wait.h>
#include <sys/resource.h>
#include <unistd.h>
#include <stdio.h>
#include <stdlib.h>
#include <errno.h>
int main(int argc,char **argv){
 if(argc<2)return 2;
 pid_t child=fork();if(child<0){perror("fork");return 2;}
 if(child==0){execvp(argv[1],argv+1);perror("execvp");_exit(127);}
 int status;struct rusage usage;
 while(wait4(child,&status,0,&usage)<0){if(errno!=EINTR){perror("wait4");return 2;}}
 fprintf(stderr,"peak_rss_kib=%ld\n",usage.ru_maxrss);
 if(WIFEXITED(status))return WEXITSTATUS(status);
 return 128+WTERMSIG(status);
}
