//! Expression-to-expression acting on the 15 × 10 LED matrix.
use super::{atlas,CellPose,Color32,Lights};

#[derive(Clone,Copy)]
pub(super) enum Action { Breathe,Smile,Bow,Wink,Heart,Startle,Frown,Cry,Worry,Think,Focus,Listen,Sleep,Kiss,Strain,Blush,Peek,Chew,Cheer,Scan,Press,Connect,Release,Flow,Weather,Warn }
use Action::*;
const ACTIONS:[Action;atlas::PATTERNS.len()]=[
    Breathe, // 平静
    Smile, // 开心
    Bow, // 道歉
    Wink, // 眨眼致意
    Heart, // 心动
    Startle, // 注意
    Frown, // 生气
    Cry, // 哭泣
    Worry, // 担心
    Startle, // 惊喜
    Think, // 灵感
    Focus, // 专注
    Listen, // 听歌
    Sleep, // 打盹
    Kiss, // 飞吻
    Strain, // 用力
    Blush, // 害羞
    Heart, // 抱心
    Worry, // 受挫
    Cheer, // 庆祝
    Chew, // 饼干
    Startle, // 礼物
    Startle, // 收到消息
    Flow, // 传输中
    Focus, // 专注冲刺
    Flow, // 充电中
    Worry, // 晕乎乎
    Sleep, // 无聊
    Scan, // 扫描
    Cheer, // 充电完成
    Peek, // 好奇打量
    Sleep, // 哈欠
    Smile, // 收到啦
    Peek, // 偷瞄
    Listen, // 轻声
    Listen, // 正常音量
    Startle, // 大音量
    Release, // 静音
    Press, // 大写开启
    Press, // 小写输入
    Press, // 数字键开启
    Release, // 数字键关闭
    Connect, // 网络接通
    Worry, // 网络断开
    Focus, // 电池供电
    Press, // 切换到中文
    Connect, // 设备连上
    Release, // 设备断开
    Startle, // 收到邮件
    Chew, // 抿水微笑
    Chew, // 期待开饭
    Cheer, // 下班雀跃
    Peek, // 目光追随
    Think, // 举手提问
    Cheer, // 生日祝福
    Strain, // 久坐提醒
    Startle, // 会议将开始
    Warn, // 闹钟响起
    Smile, // 待办完成
    Cheer, // 专注结束
    Cheer, // 晴天
    Weather, // 多云
    Weather, // 阴天
    Weather, // 小雨
    Weather, // 大雨
    Warn, // 雷雨
    Weather, // 下雪
    Scan, // 起雾
    Flow, // 大风
    Warn, // 高温预警
    Warn, // 寒潮预警
    Warn, // 冰雹
    Cheer, // 雨后彩虹
    Weather, // 沙尘
    Press, // 切换到英文
    Press, // 复制
    Press, // 剪切
    Press, // 粘贴
    Release, // 撤销
    Flow, // 重做
    Startle, // 新建文件
    Think, // 重命名
    Focus, // 文件只读
    Smile, // 保存成功
    Release, // 移入回收站
    Connect, // 恢复文件
    Scan, // 搜索中
    Startle, // 找到结果
    Worry, // 无搜索结果
    Strain, // 正在压缩
    Smile, // 压缩完成
    Cheer, // 传输完成
    Frown, // 传输失败
    Warn, // 磁盘空间不足
    Scan, // 网络连接中
    Flow, // 飞行模式开启
    Release, // 飞行模式关闭
    Connect, // 热点开启
    Release, // 热点关闭
    Connect, // 蓝牙开启
    Release, // 蓝牙关闭
    Connect, // 插入U盘
    Release, // 安全弹出U盘
    Warn, // U盘读取失败
    Flow, // 正在打印
    Cheer, // 打印完成
    Sleep, // 视频暂停
    Flow, // 下一首
    Peek, // 上一首
    Flow, // 循环播放
    Scan, // 随机播放
    Listen, // 耳机接入
    Listen, // 麦克风开启
    Release, // 麦克风静音
    Peek, // 摄像头开启
    Release, // 摄像头关闭
    Focus, // 屏幕共享中
    Release, // 屏幕共享结束
    Startle, // 调高亮度
    Sleep, // 调低亮度
    Connect, // 接入外接屏
    Sleep, // 深色模式
    Startle, // 进入全屏
    Release, // 退出全屏
    Focus, // 窗口分屏
    Peek, // 显示桌面
    Focus, // 正在录屏
    Smile, // 截图完成
    Worry, // 低电量
    Connect, // 接入电源
    Breathe, // 省电模式
    Press, // 锁定屏幕
    Release, // 解锁屏幕
    Sleep, // 进入睡眠
    Startle, // 电脑唤醒
    Sleep, // 开启勿扰
    Flow, // 系统更新中
    Cheer, // 更新完成
    Frown, // 更新失败
    Think, // 等待重启
    Worry, // 打印已取消
    Chew, // 喝水提醒 · 提醒画板
    Strain, // 起身提醒 · 提醒画板
    Focus, // 待办提醒 · 提醒画板
    Release, // 设备断开提醒 · 提醒画板
];

pub(super) fn action(id:usize)->Action { ACTIONS[atlas::PATTERN_IDS.get(id).copied().unwrap_or(0)] }
pub(super) fn duration(id:usize)->f64 {
    match action(id) {
        Frown|Listen=>1.12,Heart=>0.88,Wink=>0.48,Cry|Bow|Sleep=>0.98,
        Think|Focus|Breathe|Weather|Scan=>0.82, _=>0.66,
    }
}
pub(super) type Frame=[Color32;150];

#[derive(Clone,Copy)]
struct Mask { columns:[u16;15],ink:Color32 }
impl Default for Mask {fn default()->Self{Self{columns:[0;15],ink:Color32::TRANSPARENT}}}
impl Mask{
    fn add(&mut self,x:usize,y:usize,ink:Color32){self.columns[x]|=1<<y;self.ink=ink;}
    fn xs(&self)->u16 {self.columns.iter().enumerate().fold(0,|bits,(x,col)|bits|(((*col!=0)as u16)<<x))}
    fn center(&self)->(f32,f32){
        let xs=self.xs();let ys=self.columns.iter().fold(0,|a,b|a|b);
        let mid=|bits:u16|if bits==0{0.}else{(bits.trailing_zeros() + 15-bits.leading_zeros()) as f32*0.5};
        (mid(xs),mid(ys))
    }
}

/// Two eyes, white facial details, and the five accessory inks stay separate.
fn layers(pose:&CellPose,lights:&Lights,dark:bool)->[Mask;8] {
    let mut parts=[Mask::default();8];
    for y in 0..10 {for x in 0..15 {
        let c=lights.pixel(pose,x,y,dark);
        if c.a()==0{continue;}
        let cell=pose.pattern[y][x];
        let role=if cell>b'1'{usize::from(cell-b'2')+3}
        else if lights.id==7 && y>=5 && matches!(x,2|3|11|12) && cell==b'0'{5}
        else{pose.eyes.iter().position(|&[l,t,r,b]|(l..=r).contains(&(x as u8)) && (t..=b).contains(&(y as u8))).unwrap_or(2)};
        parts[role].add(x,y,c);
    }}
    parts
}
fn lerp(a:f32,b:f32,t:f32)->f32 {a+(b-a)*t}
fn stamp(frame:&mut Frame,x:f32,y:f32,ink:Color32){
    let x=x.round() as i32;let y=y.round() as i32;
    if (0..15).contains(&x)&&(0..10).contains(&y){frame[(y*15+x)as usize]=ink;}
}
fn rank(bits:u16,index:u32,count:u32)->usize{
    let n=bits.count_ones()-1;
    let index=if count<=1 {n/2} else {(index*n+(count-1)/2)/(count-1)};
    let mut rest=bits;
    for _ in 0..index{rest&=rest-1;}
    rest.trailing_zeros() as usize
}

/// Match corresponding occupied columns, then match the lit intervals
/// in each column. Both silhouettes change shape throughout the movement.
fn contour(out:&mut Frame,a:&Mask,b:&Mask,t:f32) {
    let (xs,xt)=(a.xs(),b.xs());
    if xs==0 || xt==0{
        if xs!=0 {place(out,a,1.-t,0.,0.,0.);} else {place(out,b,t,0.,0.,0.);}
        return;
    }
    let ink=crate::paint::mix(a.ink,b.ink,t);
    let width=lerp(xs.count_ones() as f32,xt.count_ones() as f32,t).round() as u32;
    for i in 0..width{
        let (a_x,b_x)=(rank(xs,i,width),rank(xt,i,width));
        let (ya,yb)=(a.columns[a_x],b.columns[b_x]);
        let height=lerp(ya.count_ones() as f32,yb.count_ones() as f32,t).round() as u32;
        let x=lerp(a_x as f32,b_x as f32,t);
        for j in 0..height{
            stamp(out,x,lerp(rank(ya,j,height) as f32,rank(yb,j,height) as f32,t),ink);
        }
    }
}
fn place(out:&mut Frame,mask:&Mask,scale:f32,dx:f32,dy:f32,angle:f32){
    if scale<=0.02 || mask.xs()==0{return;}
    let (cx,cy)=mask.center();
    let (sin,cos)=angle.sin_cos();
    for (x,&column) in mask.columns.iter().enumerate(){
        let mut bits=column;
        while bits!=0{
            let y=bits.trailing_zeros() as f32; bits&=bits-1;
            let (u,v)=((x as f32-cx)*scale,(y-cy)*scale);
            stamp(out,cx+cos*u-sin*v+dx,cy+sin*u+cos*v+dy,mask.ink);
        }
    }
}

impl Action{
    /// A hand-drawn in-between for each eye, in local coordinates. Patterns
    /// face inwards; the other eye mirrors them, except for one-sided gestures.
    fn eye(self,right:bool)->&'static [&'static [u8]]{
        match self{
            Breathe=>&[b"11",b"11",b"11"],
            Smile|Cheer=>&[b"0110",b"1001"], Bow=>&[b"1001",b"0110"],
            Wink if right=>&[b"000",b"111"], Wink=>&[b"11",b"11",b"11"],
            Heart=>&[b"101",b"111",b"010"],Startle=>&[b"0110",b"1001",b"0110"],
            Frown=>&[b"1100",b"0111"], Cry=>&[b"1001",b"0110"],
            Worry=>&[b"0011",b"1110"],Think if right=>&[b"011",b"001"],Think=>&[b"11",b"11",b"11"],
            Focus=>&[b"1111",b"0011"],Listen=>&[b"011",b"100"],
            Sleep=>&[b"1111"],Kiss=>&[b"110",b"011"],Strain=>&[b"1100",b"0110",b"0011"],
            Blush=>&[b"001",b"110"], Peek if right=>&[b"111"],Peek=>&[b"011",b"011"],
            Chew=>&[b"011",b"101"],Scan=>&[b"011",b"011",b"011"],
            Press=>&[b"111",b"011"],Connect=>&[b"011",b"101",b"011"],
            Release=>&[b"110",b"011"],Flow=>&[b"0110",b"0011"],Weather=>&[b"110",b"111"],
            Warn=>&[b"011",b"111",b"011"],
        }
    }
    fn key(self,a:&Mask,b:&Mask,right:bool,dark:bool)->Mask{
        let (ax,ay)=a.center();let (bx,by)=b.center();
        let (shift_x,shift_y)=match self {
            Bow|Sleep=>(0.,1.),Cheer|Startle=>(0.,-1.),Think|Peek|Scan=>(1.,0.),
            Heart|Frown=>(if right{-0.5}else{0.5},0.),Listen=>(-0.5,0.5),_ =>(0.,0.)
        };
        let rows=self.eye(right);let width=rows[0].len();
        let cx=lerp(ax,bx,0.47)+shift_x;let cy=lerp(ay,by,0.47)+shift_y;
        let l=(cx-(width-1)as f32*0.5).round().clamp(0.,(15-width)as f32)as usize;
        let top=(cy-(rows.len()-1)as f32*0.5).round().clamp(0.,(10-rows.len())as f32)as usize;
        let ink=if matches!(self,Heart){if dark{Color32::from_rgb(125,89,106)}else{Color32::from_rgb(255,179,211)}}else{crate::paint::mix(a.ink,b.ink,0.47)};
        let mut m=Mask::default();
        for (y,row) in rows.iter().enumerate(){for (x,&cell) in row.iter().enumerate(){
            if cell==b'1'{m.add(l+if right{width-1-x}else{x},top+y,ink);}
        }}
        m
    }
    fn prop(self,out:&mut Frame,m:&Mask,progress:f32,enter:bool){
        if m.xs()==0{return;}
        let s=progress.clamp(0.,1.);
        let d=1.-s;
        if m.xs().count_ones() >= 11 && !matches!(self, Listen | Cry) {
            // An enclosing shape opens around the eyes, never into a centre dot.
            if s>0.02 {
                let open = s * (2. - s);
                place(out,m,0.68+0.32*open,0.,-1.2*(1.-open),0.);
            }
            return;
        }
        let (scale,dx,dy,angle)=match self{
            Listen=>(0.52+0.48*s,2.8*d,-1.1*d,-0.72*d),
            Connect=>(0.75+0.25*s,2.7*d,0.,0.),
            Release=>(0.65+0.35*s,-2.4*d,0.,0.12*d),
            Flow|Scan=>(0.64+0.36*s,2.3*d,0.,0.),
            Press|Strain|Frown=>(s,0.,-0.8*d,0.),
            Weather|Sleep|Bow=>(0.38+0.62*s,-d,-1.4*d,0.15*d),
            Cheer|Smile|Heart|Kiss=>(s,0.,1.6*d,0.25*d),
            Think|Peek|Wink|Blush=>(s,0.8*d,0.,-0.25*d),
            _=>(s,0.,d,0.),
        };
        if s>0.01 {place(out,m,scale,dx*if enter{1.}else{-1.},dy,angle);}
    }
}

pub(super) fn frame(from:&CellPose,prev:&Lights,to:&CellPose,next:&Lights,t:f32,dark:bool)->Frame{
    let a=layers(from,prev,dark);let b=layers(to,next,dark);
    let mut out=[Color32::TRANSPARENT;150];
    let enter=action(next.id);let exit=action(prev.id);
    let eye_t=if matches!(enter,Listen){((t-0.14)/0.86).clamp(0.,1.)}else{t};
    // Draw accessories underneath the expression throughout the turn.
    for i in 3..8{
        if a[i].columns==b[i].columns && a[i].ink==b[i].ink {place(&mut out,&a[i],1.,0.,0.,0.);continue;}
        exit.prop(&mut out,&a[i],1.-t/0.42,false);
        let start=match enter{Listen=>0.03,Cry=>0.48,Frown=>0.58,_=>0.26};
        let progress=((t-start)/(1.-start)).clamp(0.,1.);
        if matches!(enter,Cry) && i==5 && progress>0. && progress<1. {
            // Each tear starts at its own eye and travels towards its cheek.
            for (x,&bits) in b[i].columns.iter().enumerate() {
                if bits==0{continue;}
                let eye=usize::from(x>=7);
                let (cx,cy)=b[eye].center();
                let mut rows=bits;
                while rows!=0 {let y=rows.trailing_zeros();rows&=rows-1;
                    stamp(&mut out,lerp(cx,x as f32,progress),lerp(cy+1.,y as f32,progress),b[i].ink);
                }
            }
        } else {enter.prop(&mut out,&b[i],progress,true);}
    }
    // Facial details keep continuity even when one of the drawings has no mouth.
    contour(&mut out,&a[2],&b[2],t);
    for i in 0..2{
        if a[i].xs()==0 || b[i].xs()==0{contour(&mut out,&a[i],&b[i],eye_t);continue;}
        let mut key=enter.key(&a[i],&b[i],i==1,dark);
        let lid=from.lids[i]+(to.lids[i]-from.lids[i])*eye_t;
        if lid>0. {let (_,cy)=key.center();let mut pressed=Mask::default();
            for (x,&bits) in key.columns.iter().enumerate(){for y in 0..10{
                if bits & (1<<y)!=0 {pressed.add(x,(cy+(y as f32-cy)*(1.-lid)).round() as usize,key.ink);}
            }}
            key=pressed;
        }
        if eye_t<0.45 {contour(&mut out,&a[i],&key,eye_t/0.45);}
        else {contour(&mut out,&key,&b[i],(eye_t-0.45)/0.55);}
    }
    out
}


/// Give each acting family a brief gesture followed by a long quiet hold.
pub(super) fn idle(id:usize,time:f64)->(eframe::egui::Vec2,[f32;2]){
    use eframe::egui::vec2;
    if id == 13 { return (eframe::egui::Vec2::ZERO, [0.;2]); }
    let (period,active)=idle_timing(id);
    let phase=(time.rem_euclid(f64::from(period)) as f32)/active;
    if phase>=1.{return (eframe::egui::Vec2::ZERO,[0.;2]);}
    let pulse=(phase*std::f32::consts::PI).sin().powi(2);
    let (x,y,left,right)=match action(id){
        Bow|Chew|Press=>(0.,0.65,0.64,0.5),
        Sleep|Smile|Cheer=>(0.,-0.3,0.70,0.57),
        Scan|Flow=>(1.,0.,0.,0.),
        Think|Peek|Wink=>(0.6,-0.3,0.23,0.82),
        Connect|Startle|Warn=>(0.65,-0.45,0.,0.2),
        Release|Worry=>(-0.65,0.45,0.55,0.23),
        Listen|Blush|Kiss=>(-0.45,0.3,0.55,0.3),
        Strain|Focus|Frown=>(0.35,-0.25,0.75,0.62),
        Weather|Breathe=>(0.,-0.65,0.15,0.14),
        Heart|Cry=>(0.,0.,0.,0.),
    };
    (vec2(x,y)*pulse,[left*pulse,right*pulse])
}
pub(super) fn idle_timing(id:usize)->(f32,f32){(4.5+(id%5) as f32*0.33,0.84)}
