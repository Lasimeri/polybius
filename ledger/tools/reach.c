/* reach.c: file-level import-graph reachability for a pnpm TypeScript monorepo.
 * Provenance: written by the ZCodium index agent on 2026-11-24 (index/scratch-zcodium/reach.c);
 * extended here with <outprefix>.edges.tsv (kind R|T, importer, imported) for the port ledger.
 *
 * usage: reach <pkgmap.tsv> <outprefix> <entry-file>...
 *   pkgmap.tsv : "name<TAB>absdir" per workspace package
 *   writes <outprefix>.files.tsv  (mode, package, lines, nonblank, path) for every reached file
 *          <outprefix>.ext.tsv    (mode, external-package, importing-file-count)
 *          <outprefix>.unres.tsv  (importer, specifier) for workspace/relative specifiers not resolved
 *   prints per-package summary for two modes:
 *     R = runtime edges only (type-only imports, `import type`, `export type`, `typeof import()`,
 *         `import("x").Type` are not followed)
 *     A = all edges (runtime + type)
 *
 * Specifier extraction runs on a comment-stripped copy of each file (strings kept). Resolution:
 *   relative   -> path + {"", .ts .tsx .mts .cts .js .mjs .cjs .d.ts, /index.ts, /index.tsx, /index.js}
 *                 with a trailing .js/.mjs/.cjs/.jsx first rewritten to the TS twin when that exists
 *   @scope/pkg[/sub] of a mapped package -> package.json "exports" entry (string or the first of
 *                 import/default/node/require/types inside the object); dist/ -> src/, .d.ts/.js -> .ts;
 *                 fallback src/<sub>.ts, src/<sub>/index.ts, <sub>
 *   #alias/rest -> owning package's package.json "imports" "#alias/*" target
 * Self-checks: entry files must resolve; per-package sums must equal totals; every reached file
 * must belong to exactly one package or to "(none)".
 */
#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>
#include <sys/stat.h>
#include <limits.h>

#define MAXPKG 128
typedef struct { char name[128]; char dir[PATH_MAX]; char *pj; long lines[2], nb[2], files[2]; } Pkg;
static Pkg pk[MAXPKG]; static int npk;

/* ---------- string hash set / map ---------- */
typedef struct Ent { char *k; int mode; int v; struct Ent *nx; } Ent;
#define HB 65536
static Ent *seen[HB];
static unsigned hs(const char *s){ unsigned h=2166136261u; while(*s){h^=(unsigned char)*s++; h*=16777619u;} return h&(HB-1); }
static Ent *find(Ent **t,const char *k){ for(Ent *e=t[hs(k)];e;e=e->nx) if(!strcmp(e->k,k)) return e; return 0; }
static Ent *add(Ent **t,const char *k){ Ent *e=find(t,k); if(e) return e; e=calloc(1,sizeof *e); e->k=strdup(k); unsigned h=hs(k); e->nx=t[h]; t[h]=e; return e; }

static Ent *ext[HB];      /* key "pkg\tfile" for dedupe */
static Ent *extc[HB];     /* key pkg -> count */

static int isfile(const char *p){ struct stat st; return stat(p,&st)==0 && S_ISREG(st.st_mode); }
static char *slurp(const char *p,long *n){ FILE *f=fopen(p,"rb"); if(!f) return 0; fseek(f,0,SEEK_END); long z=ftell(f); fseek(f,0,SEEK_SET); char *b=malloc(z+1); if(fread(b,1,z,f)!=(size_t)z){fclose(f);free(b);return 0;} b[z]=0; fclose(f); if(n)*n=z; return b; }

static void normpath(char *p){ /* collapse ./ and ../ in absolute path */
  char *parts[512]; int np=0; char tmp[PATH_MAX]; strncpy(tmp,p,PATH_MAX-1); tmp[PATH_MAX-1]=0;
  for(char *s=strtok(tmp,"/");s;s=strtok(0,"/")){ if(!strcmp(s,".")) continue; if(!strcmp(s,"..")){ if(np) np--; continue;} parts[np++]=s; }
  char out[PATH_MAX]; out[0]=0; for(int i=0;i<np;i++){ strcat(out,"/"); strcat(out,parts[i]); } if(!np) strcpy(out,"/");
  strcpy(p,out);
}

static int owner(const char *path){ int best=-1; size_t bl=0; for(int i=0;i<npk;i++){ size_t l=strlen(pk[i].dir); if(!strncmp(path,pk[i].dir,l)&&path[l]=='/'&&l>bl){bl=l;best=i;} } return best; }

static int tryext(const char *base,char *out){
  static const char *sx[]={"",".ts",".tsx",".mts",".cts",".js",".mjs",".cjs",".jsx",".d.ts","/index.ts","/index.tsx","/index.js","/index.mjs","/index.d.ts",0};
  char b[PATH_MAX];
  /* rewrite trailing .js family to TS twin first */
  const char *js[]={".js",".mjs",".cjs",".jsx",0}; const char *tw[]={".ts",".mts",".cts",".tsx",0};
  size_t L=strlen(base);
  for(int i=0;js[i];i++){ size_t l=strlen(js[i]); if(L>l&&!strcmp(base+L-l,js[i])){
      snprintf(b,sizeof b,"%.*s%s",(int)(L-l),base,tw[i]); if(isfile(b)){strcpy(out,b);return 1;}
      if(i==0){ snprintf(b,sizeof b,"%.*s.tsx",(int)(L-l),base); if(isfile(b)){strcpy(out,b);return 1;} } } }
  for(int i=0;sx[i];i++){ snprintf(b,sizeof b,"%s%s",base,sx[i]); if(isfile(b)){strcpy(out,b);return 1;} }
  return 0;
}

/* find JSON string value after key within [s,e). returns malloc'd target or NULL. */
static char *json_target_after(const char *v){
  while(*v&&isspace((unsigned char)*v)) v++;
  if(*v=='"'){ const char *q=strchr(v+1,'"'); if(!q) return 0; return strndup(v+1,q-v-1); }
  if(*v=='{'){ int d=0; const char *e=v; for(;*e;e++){ if(*e=='{')d++; else if(*e=='}'){ if(--d==0) break; } }
    static const char *pref[]={"\"import\"","\"default\"","\"node\"","\"require\"","\"types\"",0};
    for(int i=0;pref[i];i++){ const char *k=strstr(v,pref[i]); if(k&&k<e){ k+=strlen(pref[i]); while(*k&&*k!=':') k++; if(*k==':'){ char *r=json_target_after(k+1); if(r) return r; } } }
  }
  return 0;
}
static char *pj_lookup(const char *pj,const char *section,const char *key){
  const char *s=strstr(pj,section); if(!s) return 0;
  char kk[600]; snprintf(kk,sizeof kk,"\"%s\"",key);
  const char *k=strstr(s,kk); if(!k) return 0;
  k+=strlen(kk); while(*k&&isspace((unsigned char)*k)) k++; if(*k!=':') return 0;
  return json_target_after(k+1);
}
static int map_target(int pi,const char *t,const char *star,char *out){
  char rel[PATH_MAX]; strncpy(rel,t,sizeof rel-1); rel[sizeof rel-1]=0;
  if(star){ char *w=strchr(rel,'*'); if(w){ char tmp[PATH_MAX]; snprintf(tmp,sizeof tmp,"%.*s%s%s",(int)(w-rel),rel,star,w+1); strcpy(rel,tmp);} }
  char *r=rel; if(!strncmp(r,"./",2)) r+=2;
  char b[PATH_MAX];
  if(!strncmp(r,"dist/",5)){ snprintf(b,sizeof b,"%s/src/%s",pk[pi].dir,r+5); size_t L=strlen(b);
    if(L>5&&!strcmp(b+L-5,".d.ts")) b[L-5]=0; else if(L>3&&!strcmp(b+L-3,".js")) b[L-3]=0;
    if(tryext(b,out)) return 1; }
  snprintf(b,sizeof b,"%s/%s",pk[pi].dir,r); size_t L=strlen(b);
  if(L>5&&!strcmp(b+L-5,".d.ts")){ char c[PATH_MAX]; snprintf(c,sizeof c,"%.*s",(int)(L-5),b); if(tryext(c,out)) return 1; }
  return tryext(b,out);
}

typedef struct { char *path; int pkg; } Q;
static Q *queue; static int qh,qt,qcap;
static void enqueue(const char *p,int mode){
  char key[PATH_MAX+4]; snprintf(key,sizeof key,"%d:%s",mode,p);
  if(find(seen,key)) return; add(seen,key);
  if(qt==qcap){ qcap=qcap?qcap*2:4096; queue=realloc(queue,qcap*sizeof *queue); }
  queue[qt].path=strdup(p); queue[qt].pkg=owner(p); qt++;
}

static FILE *ff,*fe,*fu,*fg; static long unres_n,edge_n;
static long tot_lines[2],tot_nb[2],tot_files[2],none_files[2];

static void record_external(int mode,const char *spec,const char *file){
  char name[256];
  if(!strncmp(spec,"node:",5)){ snprintf(name,sizeof name,"node:%s",spec+5); char *s=strchr(name+5,'/'); if(s)*s=0; }
  else if(spec[0]=='@'){ const char *a=strchr(spec,'/'); if(!a){snprintf(name,sizeof name,"%s",spec);} else { const char *b=strchr(a+1,'/'); snprintf(name,sizeof name,"%.*s",(int)(b?b-spec:(long)strlen(spec)),spec);} }
  else { const char *a=strchr(spec,'/'); snprintf(name,sizeof name,"%.*s",(int)(a?a-spec:(long)strlen(spec)),spec); }
  static const char *bi[]={"fs","path","os","child_process","crypto","url","util","events","stream","net","http","https","zlib","readline","tty","assert","buffer","worker_threads","module","process","dns","timers","perf_hooks","async_hooks","v8","vm","string_decoder","querystring","sea","sqlite","test","inspector","tls","dgram","cluster",0};
  for(int i=0;bi[i];i++) if(!strcmp(name,bi[i])){ char t[300]; snprintf(t,sizeof t,"node:%s",name); strcpy(name,t); break; }
  char k[PATH_MAX+300]; snprintf(k,sizeof k,"%d\t%s\t%s",mode,name,file);
  if(find(ext,k)) return; add(ext,k);
  char k2[300]; snprintf(k2,sizeof k2,"%d\t%s",mode,name); add(extc,k2)->v++;
}

static int resolve(const char *from,int fpkg,const char *spec,char *out){
  char b[PATH_MAX];
  if(spec[0]=='.'){ char d[PATH_MAX]; strcpy(d,from); char *s=strrchr(d,'/'); *s=0; snprintf(b,sizeof b,"%s/%s",d,spec); normpath(b); return tryext(b,out); }
  if(spec[0]=='#'){
    if(fpkg<0||!pk[fpkg].pj) return 0;
    const char *sl=strchr(spec,'/'); if(!sl) return 0;
    char alias[256]; snprintf(alias,sizeof alias,"%.*s/*",(int)(sl-spec),spec);
    char *t=pj_lookup(pk[fpkg].pj,"\"imports\"",alias); if(!t) return 0;
    int r=map_target(fpkg,t,sl+1,out); free(t); return r; }
  for(int i=0;i<npk;i++){ size_t l=strlen(pk[i].name);
    if(!strncmp(spec,pk[i].name,l)&&(spec[l]==0||spec[l]=='/')){
      char key[600]; if(spec[l]==0) strcpy(key,"."); else snprintf(key,sizeof key,".%s",spec+l);
      char *t=pk[i].pj?pj_lookup(pk[i].pj,"\"exports\"",key):0;
      if(t){ int r=map_target(i,t,0,out); free(t); if(r) return 1; }
      if(pk[i].pj && spec[l]=='/'){ /* wildcard "./*" */ char *w=pj_lookup(pk[i].pj,"\"exports\"","./*"); if(w){ int r=map_target(i,w,spec+l+1,out); free(w); if(r) return 1; } }
      if(spec[l]==0){ if(pk[i].pj){ char *m=pj_lookup(pk[i].pj,"\"name\"",pk[i].name); (void)m; free(m);} snprintf(b,sizeof b,"%s/src/index",pk[i].dir); if(tryext(b,out)) return 1; snprintf(b,sizeof b,"%s/index",pk[i].dir); return tryext(b,out); }
      snprintf(b,sizeof b,"%s/src/%s",pk[i].dir,spec+l+1); if(tryext(b,out)) return 1;
      snprintf(b,sizeof b,"%s/%s",pk[i].dir,spec+l+1); return tryext(b,out);
    } }
  return -1; /* external */
}

static char *strip_comments(const char *s,long n){
  char *o=malloc(n+1); long i=0; int st=0; /* 0 code 1 ' 2 " 3 ` 4 // 5 */
  for(;i<n;i++){ char c=s[i],d=i+1<n?s[i+1]:0;
    switch(st){
      case 0: if(c=='/'&&d=='/'){st=4;o[i]=' ';} else if(c=='/'&&d=='*'){st=5;o[i]=' ';} else { if(c=='\'')st=1; else if(c=='"')st=2; else if(c=='`')st=3; o[i]=c; } break;
      case 1: case 2: o[i]=c; if(c=='\\'&&i+1<n){o[i+1]=d;i++;} else if((st==1&&c=='\'')||(st==2&&c=='"')||c=='\n') st=0; break;
      case 3: o[i]=c; if(c=='\\'&&i+1<n){o[i+1]=d;i++;} else if(c=='`') st=0; break;
      case 4: if(c=='\n'){st=0;o[i]=c;} else o[i]=' '; break;
      case 5: if(c=='*'&&d=='/'){o[i]=' ';o[i+1]=' ';i++;st=0;} else o[i]=(c=='\n')?'\n':' '; break; } }
  o[n]=0; return o;
}
/* copy of a comment-stripped buffer with every string/template body replaced by spaces (quotes kept),
 * so keyword detection never fires inside literals; offsets stay aligned with the source buffer. */
static char *blank_strings(const char *s,long n){
  char *o=malloc(n+1); int st=0;
  for(long i=0;i<n;i++){ char c=s[i];
    if(st==0){ o[i]=c; if(c=='\'')st=1; else if(c=='"')st=2; else if(c=='`')st=3; continue; }
    if(c=='\\'&&i+1<n){ o[i]=' '; o[i+1]=(s[i+1]=='\n')?'\n':' '; i++; continue; }
    if((st==1&&c=='\'')||(st==2&&c=='"')||(st==3&&c=='`')){ o[i]=c; st=0; continue; }
    if(c=='\n'&&st!=3){ o[i]=c; st=0; continue; }
    o[i]=(c=='\n')?'\n':' '; }
  o[n]=0; return o;
}
static int wb(const char *b,const char *p){ return p==b||!(isalnum((unsigned char)p[-1])||p[-1]=='_'||p[-1]=='$'||p[-1]=='.'); }
static int wa(const char *p){ return !(isalnum((unsigned char)*p)||*p=='_'||*p=='$'); }
static const char *ws(const char *p){ while(*p&&isspace((unsigned char)*p)) p++; return p; }
static int readq(const char *p,char *out,size_t cap){ char q=*p; if(q!='\''&&q!='"') return 0; const char *e=strchr(p+1,q); if(!e||(size_t)(e-p-1)>=cap) return 0; memcpy(out,p+1,e-p-1); out[e-p-1]=0; return (int)(e-p+1); }

static void process(const char *path,int pkgi,int mode){
  long n; char *raw=slurp(path,&n); if(!raw) { fprintf(stderr,"UNDECIDED: cannot read %s\n",path); return; }
  long l=0,nb=0; int any=0; for(long i=0;i<n;i++){ if(raw[i]=='\n'){l++; if(any)nb++; any=0;} else if(!isspace((unsigned char)raw[i])) any=1; } if(n&&raw[n-1]!='\n'){l++; if(any)nb++;}
  int m=mode-1; tot_lines[m]+=l; tot_nb[m]+=nb; tot_files[m]++;
  if(pkgi>=0){ pk[pkgi].lines[m]+=l; pk[pkgi].nb[m]+=nb; pk[pkgi].files[m]++; } else none_files[m]++;
  fprintf(ff,"%c\t%s\t%ld\t%ld\t%s\n",mode==1?'R':'A',pkgi>=0?pk[pkgi].name:"(none)",l,nb,path);
  int isdts=strlen(path)>5&&!strcmp(path+strlen(path)-5,".d.ts");
  char *src=strip_comments(raw,n); free(raw);
  char *c=blank_strings(src,n);
#define AT(ptr) (src+((ptr)-c))
  for(char *p=c;*p;p++){
    char spec[1024]; int typeonly=-1; const char *q=0;
    if(!strncmp(p,"from",4)&&wb(c,p)&&wa(p+4)){ q=ws(p+4); if(*q!='\''&&*q!='"') continue;
      /* nearest preceding import/export keyword */
      char *k=p; int found=0; while(k>c){ k--; if((!strncmp(k,"import",6)||!strncmp(k,"export",6))&&wb(c,k)&&wa(k+6)){found=1;break;} }
      typeonly=0; if(found){ const char *t=ws(k+6); if(!strncmp(t,"type",4)&&(isspace((unsigned char)t[4])||t[4]=='{'||t[4]=='*')) typeonly=1; }
    } else if(!strncmp(p,"import",6)&&wb(c,p)&&wa(p+6)){ const char *t=ws(p+6);
      if(*t=='('){ q=ws(t+1); if(*q!='\''&&*q!='"') continue; typeonly=0;
        /* typeof import("x") */ const char *b=p; while(b>c&&isspace((unsigned char)b[-1])) b--; if(b-c>=6&&!strncmp(b-6,"typeof",6)) typeonly=1;
        char tmp[1024]; int qn=readq(AT(q),tmp,sizeof tmp); if(qn){ const char *a=ws(q+qn); if(*a==')'){ a++; if(*a=='.'&&isupper((unsigned char)a[1])) typeonly=1; } } }
      else if(*t=='\''||*t=='"'){ q=t; typeonly=0; } else continue;
    } else if(!strncmp(p,"require",7)&&wb(c,p)&&wa(p+7)){ const char *t=ws(p+7); if(*t!='(') continue; q=ws(t+1); if(*q!='\''&&*q!='"') continue; typeonly=0; }
    else continue;
    int qn=readq(AT(q),spec,sizeof spec); if(!qn) continue;
    if(isdts) typeonly=1;
    if(mode==1&&typeonly) continue;
    char out[PATH_MAX]; int r=resolve(path,pkgi,spec,out);
    if(r==1){ enqueue(out,mode); if(mode==2){ fprintf(fg,"%c\t%s\t%s\n",typeonly?'T':'R',path,out); edge_n++; } }
    else if(r==0){ fprintf(fu,"%c\t%s\t%s\n",mode==1?'R':'A',path,spec); unres_n++; }
    else record_external(mode,spec,path);
  }
  free(c); free(src);
}

int main(int argc,char **argv){
  if(argc<4){ fprintf(stderr,"usage: reach pkgmap.tsv outprefix entry...\n"); return 2; }
  FILE *m=fopen(argv[1],"r"); if(!m){perror(argv[1]);return 2;} char line[PATH_MAX+200];
  while(fgets(line,sizeof line,m)){ char *t=strchr(line,'\t'); if(!t) continue; *t=0; char *d=t+1; d[strcspn(d,"\r\n")]=0;
    if(npk==MAXPKG){fprintf(stderr,"too many packages\n");return 2;}
    strcpy(pk[npk].name,line); strcpy(pk[npk].dir,d); char pj[PATH_MAX+20]; snprintf(pj,sizeof pj,"%s/package.json",d); pk[npk].pj=slurp(pj,0); npk++; }
  fclose(m);
  char fn[PATH_MAX]; snprintf(fn,sizeof fn,"%s.files.tsv",argv[2]); ff=fopen(fn,"w");
  snprintf(fn,sizeof fn,"%s.ext.tsv",argv[2]); fe=fopen(fn,"w"); snprintf(fn,sizeof fn,"%s.unres.tsv",argv[2]); fu=fopen(fn,"w");
  snprintf(fn,sizeof fn,"%s.edges.tsv",argv[2]); fg=fopen(fn,"w"); if(!ff||!fe||!fu||!fg){ perror(argv[2]); return 2; }
  for(int mode=1;mode<=2;mode++){
    qh=qt=0;
    for(int i=3;i<argc;i++){ char rp[PATH_MAX]; if(!realpath(argv[i],rp)||!isfile(rp)){ fprintf(stderr,"CHECK FAIL: entry %s unresolved\n",argv[i]); return 1;} enqueue(rp,mode); }
    while(qh<qt){ Q q=queue[qh++]; process(q.path,q.pkg,mode); }
  }
  for(int h=0;h<HB;h++) for(Ent *e=extc[h];e;e=e->nx){ char md=e->k[0]=='1'?'R':'A'; fprintf(fe,"%c\t%s\t%d\n",md,e->k+2,e->v); }
  fclose(ff); fclose(fe); fclose(fu); fclose(fg);
  printf("mode\tpackage\tfiles\tlines\tnonblank\n");
  for(int mm=0;mm<2;mm++){ long sl=0,sn=0,sf=0;
    for(int i=0;i<npk;i++) if(pk[i].files[mm]){ printf("%c\t%s\t%ld\t%ld\t%ld\n",mm?'A':'R',pk[i].name,pk[i].files[mm],pk[i].lines[mm],pk[i].nb[mm]); sl+=pk[i].lines[mm]; sn+=pk[i].nb[mm]; sf+=pk[i].files[mm]; }
    printf("%c\tTOTAL\t%ld\t%ld\t%ld\t(none-owned files: %ld)\n",mm?'A':'R',tot_files[mm],tot_lines[mm],tot_nb[mm],none_files[mm]);
    if(sf+none_files[mm]!=tot_files[mm]) printf("CHECK FAIL: package file sum %ld + none %ld != total %ld\n",sf,none_files[mm],tot_files[mm]);
    else printf("CHECK OK mode %c: per-package sums match totals (files %ld)\n",mm?'A':'R',tot_files[mm]);
  }
  printf("unresolved workspace/relative specifiers: %ld\nresolved import edges written (all-edges mode): %ld\n",unres_n,edge_n);
  return 0;
}
