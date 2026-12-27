#import "metal.h"
#import <ImageIO/ImageIO.h>

// 手绘角色与 view/dodoArt.js 使用相同的设计坐标和路径。
typedef CGContextRef G;
enum { Ink=0x080909, Paper=0xffffff, Print=0x6194a9, Letter=0x226477, Pale=0xfff3b0 };
static void color(G g,int c) {
    CGFloat r=(c>>16)/255., b=(c&255)/255., green=((c>>8)&255)/255.;
    CGContextSetRGBFillColor(g,r,green,b,1);
    CGContextSetRGBStrokeColor(g,r,green,b,1);
}
static void stroke(G g,int c,double width) {
    color(g,c); CGContextSetLineWidth(g,width); CGContextStrokePath(g);
}
static void dot(G g,double x,double y,double w,double h,int c,double angle) {
    CGContextSaveGState(g); CGContextTranslateCTM(g,x,y); CGContextRotateCTM(g,angle);
    color(g,c); CGContextFillEllipseInRect(g,CGRectMake(-w,-h,w*2,h*2));
    CGContextRestoreGState(g);
}
// 仅消费下方内置常量的绝对坐标，不接受外部路径。
static void tracePath(G g,const char *s) {
    CGContextBeginPath(g);
    while (*s) {
        char op=*s++;
        if (op==' ') continue;
        if (op=='Z') { CGContextClosePath(g); continue; }
        int n=op=='V'?1:op=='Q'?4:op=='C'?6:2;
        double a[6]={0};
        for (int i=0;i<n;i++) { char *end; a[i]=strtod(s,&end); s=end; }
        switch (op) {
            case 'M': CGContextMoveToPoint(g,a[0],a[1]); break;
            case 'L': CGContextAddLineToPoint(g,a[0],a[1]); break;
            case 'V': CGContextAddLineToPoint(g,CGContextGetPathCurrentPoint(g).x,a[0]); break;
            case 'C': CGContextAddCurveToPoint(g,a[0],a[1],a[2],a[3],a[4],a[5]); break;
            case 'Q': CGContextAddQuadCurveToPoint(g,a[0],a[1],a[2],a[3]); break;
        }
    }
}
static void path(G g,const char *s,int fill,int line,double width) {
    tracePath(g,s);
    if (fill && line) {
        CGPathRef outline=CGContextCopyPath(g);
        color(g,fill); CGContextFillPath(g); CGContextAddPath(g,outline); CGPathRelease(outline);
    }
    if (line) stroke(g,line,width);
    else { color(g,fill); CGContextFillPath(g); }
}
static void face(G g,const double *p,BOOL rim) {
    CGContextSaveGState(g);
    CGContextTranslateCTM(g,p[1],p[2]-96);
    CGContextRotateCTM(g,p[3]);
    CGContextScaleCTM(g,1+p[4]*.48,1-p[4]);
    CGContextMoveToPoint(g,0,-44); CGContextAddQuadCurveToPoint(g,-1,-57,p[8],p[9]);
    stroke(g,rim?Paper:Ink,rim?13:8.8);
    dot(g,p[8],p[9],rim?9.9:7.8,rim?7.2:5.2,rim?Paper:Ink,rim?0:-.04);
    CGContextTranslateCTM(g,-96,-86);
    const char *left="M44 68 C26 68 11 106 40 104 C56 103 61 67 44 68Z";
    const char *right="M155 67 C185 64 184 99 157 101 C140 102 140 69 155 67Z";
    const char *head="M92 37 C134 33 157 53 157 84 C157 114 127 136 96 136 C65 136 39 122 40 90 C41 61 60 40 92 37Z";
    double turn=p[32],front=cos(turn),side=sin(turn);
    CGContextSaveGState(g);
    if (turn) {
        CGContextTranslateCTM(g,96,0);
        CGContextScaleCTM(g,.35+.65*fabs(front),1);
        CGContextTranslateCTM(g,-96,0);
    }
    path(g,left,rim?Paper:Ink,rim?Paper:0,4);
    path(g,right,rim?Paper:Ink,rim?Paper:0,4);
    if (!rim) path(g,"M43 77 C35 78 28 96 39 95 C45 95 49 76 43 77Z M157 76 C172 75 166 91 157 91 C151 91 151 77 157 76Z",Paper,0,0);
    CGContextRestoreGState(g);
    if (rim) { path(g,head,Paper,Paper,4); CGContextRestoreGState(g); return; }
    path(g,head,Ink,0,0);
    const char *inside="M50 90 C51 62 70 44 96 46 C127 48 145 61 145 84 C145 108 117 126 94 126 C66 126 49 113 50 90Z";
    path(g,inside,Paper,0,0);
    if (turn) {
        double earX=96-((side>0)-(side<0))*(12+55*fabs(front)),width=12*side*side;
        dot(g,earX,86,width,16,Ink,0);
        dot(g,earX,86,width*.44,8,Paper,0);
        if (front<=.02) { CGContextRestoreGState(g); return; }
        tracePath(g,inside); CGContextClip(g);
        CGContextTranslateCTM(g,96+47*side,0);
        CGContextScaleCTM(g,front,1);
        CGContextTranslateCTM(g,-96,0);
    }
    CGContextTranslateCTM(g,p[5],p[6]);
    if (p[33]>=0) {
        path(g,"M70 68 L84 75 L70 81 M122 68 L108 75 L122 81",0,Ink,5);
        dot(g,102,100,10,8,Ink,0);
    } else if (p[14]) {
        path(g,"M70 74 Q77 67 85 73 M107 72 Q114 65 121 71",0,Ink,5.7);
        path(g,"M85 95 Q107 111 124 84",0,Ink,7.8);
    } else if (p[15]) {
        dot(g,79,72,6.2,8,Ink,0); dot(g,114,72,6.2,8,Ink,0);
        dot(g,102,96,7.5,9.5,Ink,0); dot(g,102,96,2.6,4.5,Paper,0);
    } else if (p[12]) {
        path(g,"M68 75 Q76 83 84 75 M106 73 Q113 81 121 73",0,Ink,6.5);
        path(g,"M93 88 Q112 88 102 95 Q115 105 96 104",0,Ink,6.2);
    } else {
        if (p[10]) path(g,"M74 75 Q80 78 86 75 M110 74 Q115 77 120 74",0,Ink,3.6);
        else { dot(g,80,74.5,6.2,7.1,Ink,-.17); dot(g,115,73.8,5.5,5.9,Ink,.15); }
        if (p[7]) CGContextTranslateCTM(g,-p[5]*.45,-MAX(0,p[6])*.67);
        path(g,"M95.5 104 C109 112 121 104 126.5 90",0,Ink,8.3);
    }
    CGContextRestoreGState(g);
}
static void limb(G g,const double *p,const double *f,BOOL rim) {
    double side=f[0],x=f[1],y=f[2],width=f[3],angle=f[4],knee=f[5];
    double rootX=p[1]+10.5*side*(1+p[4]*.48)*cos(p[3])-35*(1-p[4])*sin(p[3]);
    double rootY=p[2]-96+10.5*side*(1+p[4]*.48)*sin(p[3])+35*(1-p[4])*cos(p[3]);
    double sn=sin(angle),cs=cos(angle),ax=x-3*sn,ay=y+3*cs;
    double guide=-MIN(10,(ay-rootY)*.32);
    CGContextMoveToPoint(g,rootX,rootY);
    CGContextAddCurveToPoint(g,rootX+(ax-rootX)*.38+knee,rootY+(ay-rootY)*.38,x-guide*sn,y+guide*cs,ax,ay);
    CGContextAddLineToPoint(g,x-10*sn,y+10*cs);
    CGPathRef leg=CGContextCopyPath(g);
    stroke(g,rim?Paper:Ink,rim?23:19);
    CGContextSaveGState(g);
    CGContextTranslateCTM(g,x,y); CGContextRotateCTM(g,angle); CGContextTranslateCTM(g,f[6],0); CGContextScaleCTM(g,side,1);
    double toe=10+26*width;
    CGContextMoveToPoint(g,-9.5,3);
    CGContextAddQuadCurveToPoint(g,-9.5,-5,0,-5); CGContextAddQuadCurveToPoint(g,8,-5,9.5,-4);
    CGContextAddCurveToPoint(g,10+13*width,-10,toe,-6,toe,6);
    CGContextAddCurveToPoint(g,toe,18,10+15*width,22,9,22);
    CGContextAddLineToPoint(g,0,22); CGContextAddQuadCurveToPoint(g,-9.5,22,-9.5,14); CGContextClosePath(g);
    color(g,rim?Paper:Ink); CGContextSetLineWidth(g,4);
    CGContextDrawPath(g,rim?kCGPathFillStroke:kCGPathFill);
    CGContextRestoreGState(g);
    if (!rim) {
        CGContextAddPath(g,leg); stroke(g,Paper,5.1);
        CGContextSaveGState(g);
        CGContextTranslateCTM(g,x,y); CGContextRotateCTM(g,angle); CGContextTranslateCTM(g,f[6],0); CGContextScaleCTM(g,side,1);
        CGContextMoveToPoint(g,-2.55,4); CGContextAddLineToPoint(g,2.55,4);
        CGContextAddQuadCurveToPoint(g,2.55,7,5,5.4);
        CGContextAddCurveToPoint(g,11,2,toe-9,0,toe-9,7);
        CGContextAddCurveToPoint(g,toe-9,13,15,13.5,5,13.5);
        CGContextAddLineToPoint(g,1,13.5); CGContextAddQuadCurveToPoint(g,-2.55,13.5,-2.55,10);
        CGContextClosePath(g); CGContextFillPath(g); CGContextRestoreGState(g);
    }
    CGPathRelease(leg);
}
static void handDrawn(G g,const double *p) {
    CGContextSetLineCap(g,kCGLineCapRound);
    CGContextSetLineJoin(g,kCGLineJoinRound);
    for (int rim=1;rim>=0;rim--) {
        limb(g,p,p+18,rim); limb(g,p,p+25,rim); face(g,p,rim);
    }
    if (p[33]>=0) {
        double u=p[33];
        CGContextSaveGState(g); CGContextTranslateCTM(g,43+46*u,-61+30*u);
        CGContextRotateCTM(g,.43); CGContextSetAlpha(g,sin(M_PI*u));
        const char *gust="M4 -6 L20 -15 M10 0 L30 0 M4 6 L20 15";
        path(g,gust,0,Paper,8); path(g,gust,0,Print,4);
        CGContextRestoreGState(g);
    }
    if (p[32]) {
        CGContextSaveGState(g); CGContextSetAlpha(g,fabs(sin(p[32])));
        const char *trail="M-64 -44 C-105 -30 -48 -15 37 -27 M50 -52 Q110 -49 63 -33";
        path(g,trail,0,Paper,6); path(g,trail,0,Print,3);
        CGContextRestoreGState(g);
    }
    if (p[37]>0) {
        CGContextSaveGState(g); CGContextTranslateCTM(g,p[34],p[35]);
        CGContextRotateCTM(g,p[36]); CGContextScaleCTM(g,p[37],p[37]);
        const char *branch="M0 0 V-14 M-5 -10 L0 -6 L5 -10";
        for (int rim=1;rim>=0;rim--) {
            for (int i=0;i<6;i++) {
                path(g,branch,0,rim?Paper:0x388ac7,rim?6:3);
                CGContextRotateCTM(g,M_PI/3);
            }
        }
        CGContextRestoreGState(g);
    }
    if (p[16]>0) {
        CGContextSaveGState(g); CGContextTranslateCTM(g,-91,-157-11*p[16]);
        CGContextRotateCTM(g,-.29); CGContextScaleCTM(g,p[16],p[16]);
        path(g,"M0 -14V4",0,Pale,7); dot(g,0,15,3.8,3.8,Pale,0); CGContextRestoreGState(g);
    }
    const double stars[][5]={{-91,-151,.39,1.07,1.24},{-112,-123,.59,.87,.65},{69,-176,.72,.84,.77},{-89,-154,1.48,.57,.48}};
    for (int i=0;i<4;i++) {
        const double *a=stars[i];
        double k=(p[17]-a[2])/a[3];
        if (k<=0 || k>=1) continue;
        double scale=a[4]*pow(sin(M_PI*k),.7);
        CGContextSaveGState(g); CGContextTranslateCTM(g,a[0],a[1]-8*k);
        CGContextRotateCTM(g,.12); CGContextScaleCTM(g,scale,scale);
        CGContextSetAlpha(g,34./255); dot(g,0,0,15,15,0xffed85,0); CGContextSetAlpha(g,1);
        const char *star="M0 -17 Q1 -2 14 0 Q1 2 0 17 Q-1 2 -14 0 Q-1 -2 0 -17Z";
        path(g,star,0xffbf43,0,0); CGContextScaleCTM(g,.53,.53); path(g,star,0xfff8d5,0,0);
        CGContextRestoreGState(g);
    }
    if (p[12]) {
        double k=fmod(p[11],1.);
        CGContextSaveGState(g); CGContextTranslateCTM(g,86+23*k,-124-35*k);
        CGContextRotateCTM(g,.19+.18*k); CGContextSetAlpha(g,pow(sin(M_PI*k),.55));
        path(g,"M-2 0 L-2 -19 Q7 -18 11 -12 L11 -7 Q5 -12 2 -12 L2 0Z",Letter,Paper,2.3);
        dot(g,-5,0,7,4.5,Letter,-.36); CGContextRestoreGState(g);
    }
    double u=p[13];
    if (u>=0 && u<1) {
        CGContextSetAlpha(g,MIN(1,u/.08));
        for (int j=0;j<8;j++) dot(g,p[1]+(j%2?1:-1)*(48+u*(19+8*(j%4))),
            -4-sin(M_PI*u)*(9+j*2.6),3.9*(1-u),3.3*(1-u),j%3?Paper:Print,0);
    }
}

static G bitmap(void *bytes,size_t w,size_t h) {
    CGColorSpaceRef space=CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    G g=CGBitmapContextCreate(bytes,w,h,8,w*4,space,(CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    CGColorSpaceRelease(space);
    return g;
}
// 最小格以预乘 RGBA 存储。边界为半开区间，再换回以脚底为原点的设计坐标。
void xq_ink_bounds(const uint8_t *rgba, double *bounds) {
    int l=64,t=64,r=0,b=0;
    for (int y=0;y<64;y++) for (int x=0;x<64;x++) if (rgba[(64*y+x)*4+3]>=24) {
        l=MIN(l,x); t=MIN(t,y); r=MAX(r,x+1); b=MAX(b,y+1);
    }
    bounds[0]=l*4-128; bounds[1]=t*4-218;
    bounds[2]=r*4-128; bounds[3]=b*4-218;
}
@implementation XQInk {
    CGImageRef _sheet;
    const void *_source;
    double _last[XQPoseLength],_bounds[4];
}
- (void)dealloc {
    if (_sheet) CGImageRelease(_sheet);
}
// 只保留当前动作的原图。描边先取四向并集，再覆盖中心，避免透明边缘变黑。
- (CGImageRef)cut:(XQSlice)src appear:(BOOL)appear index:(int)i CF_RETURNS_RETAINED {
    if (src.data!=_source) {
        if (_sheet) CGImageRelease(_sheet);
        _source=src.data;
        NSData *data=[NSData dataWithBytesNoCopy:(void *)src.data length:src.len freeWhenDone:NO];
        CGImageSourceRef file=CGImageSourceCreateWithData((__bridge CFDataRef)data,NULL);
        _sheet=file?CGImageSourceCreateImageAtIndex(file,0,NULL):NULL;
        if (file) CFRelease(file);
    }
    if (!_sheet) return NULL;
    CGImageRef cell=CGImageCreateWithImageInRect(_sheet,CGRectMake(i%6*200,i/6*200,200,200));
    if (!cell) return NULL;
    G g=bitmap(NULL,204,204);
    if (appear && i>=4 && i<=7) {
        CGContextAddArc(g,102,102,97,0,2*M_PI,0); CGContextClip(g);
    }
    int offsets[][2]={{2,0},{0,2},{4,2},{2,4}};
    for (int j=0;j<4;j++) CGContextDrawImage(g,CGRectMake(offsets[j][0],4-offsets[j][1],200,200),cell);
    CGContextSetBlendMode(g,kCGBlendModeSourceIn);
    color(g,Paper); CGContextFillRect(g,CGRectMake(0,0,204,204));
    CGContextSetBlendMode(g,kCGBlendModeNormal);
    CGContextDrawImage(g,CGRectMake(2,2,200,200),cell);
    CGImageRelease(cell);
    CGImageRef image=CGBitmapContextCreateImage(g);
    CGContextRelease(g);
    return image;
}
- (NSData *)contact:(const XQDraw *)f {
    size_t h=204*((f->contact+5)/6);
    G g=bitmap(NULL,1224,h);
    for (size_t i=0;i<f->contact;i++) {
        CGImageRef image=[self cut:f->contactSheet appear:f->contactAppear index:(int)i];
        if (!image) continue;
        CGContextDrawImage(g,CGRectMake(i%6*204,h-(i/6+1)*204,204,204),image);
        CGImageRelease(image);
    }
    CGImageRef image=CGBitmapContextCreateImage(g);
    NSBitmapImageRep *rep=[[NSBitmapImageRep alloc] initWithCGImage:image];
    CGImageRelease(image); CGContextRelease(g);
    return [rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
}
- (void)paint:(const XQDraw *)f texture:(id<MTLTexture>)atlas command:(id<MTLCommandBuffer>)cmd result:(XQResult *)out {
    const double *p=f->pose;
    BOOL same=p[0]==_last[0] && (p[0]==2 ? (p[1]==_last[1] && p[2]==_last[2]) :
        p[11]<0 && _last[11]<0 && p[10]==_last[10] && floor(p[20]*4+.5)==floor(_last[20]*4+.5) &&
        floor(p[27]*4+.5)==floor(_last[27]*4+.5));
    if (!same) {
        memcpy(_last,p,sizeof(_last));
        id<MTLBlitCommandEncoder> blit=[cmd blitCommandEncoder];
        CGImageRef previous=NULL;
        for (int level=0;level<4;level++) {
            size_t n=256>>level;
            id<MTLBuffer> buf=[atlas.device newBufferWithLength:n*n*4 options:MTLResourceStorageModeShared];
            if (!buf) { if (previous) CGImageRelease(previous); [blit endEncoding]; xq_metal_fail(); return; }
            G g=bitmap(buf.contents,n,n);
            if (previous) {
                CGContextSetInterpolationQuality(g,kCGInterpolationLow);
                CGContextDrawImage(g,CGRectMake(0,0,n,n),previous);
                CGImageRelease(previous);
            } else if (p[0]==2) {
                CGImageRef image=[self cut:f->original appear:p[1]==1 index:(int)p[2]];
                if (image) {
                    CGContextDrawImage(g,CGRectMake(26,256-218+p[3]-204,204,204),image);
                    CGImageRelease(image);
                }
            } else {
                CGContextTranslateCTM(g,128,256-218);
                CGContextScaleCTM(g,1,-1);
                handDrawn(g,p);
            }
            previous=level<3?CGBitmapContextCreateImage(g):NULL;
            CGContextRelease(g);
            if (n==64) xq_ink_bounds(buf.contents,_bounds);
            [blit copyFromBuffer:buf sourceOffset:0 sourceBytesPerRow:n*4 sourceBytesPerImage:n*n*4
                      sourceSize:MTLSizeMake(n,n,1) toTexture:atlas destinationSlice:0 destinationLevel:level
               destinationOrigin:MTLOriginMake(1792>>level,768>>level,0)];
        }
        [blit endEncoding];
    }
    memcpy(out->ink,_bounds,sizeof(_bounds));
}
@end
