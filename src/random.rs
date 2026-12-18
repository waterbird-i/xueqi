/// 每屏独立的 Park–Miller 序列。装饰起伏和游戏逻辑不能共用一条随机流。
#[derive(Debug, Clone)]
pub struct Random {
    state: u64,
    pub draws: u64,
}

impl Random {
    pub fn new(seed: u64) -> Self {
        Self {
            state: (seed % 2_147_483_647).max(1),
            draws: 0,
        }
    }
    pub fn next_int(&mut self) -> u64 {
        self.state = self.state * 16807 % 2_147_483_647;
        self.draws += 1;
        self.state
    }
    pub fn unit(&mut self) -> f64 {
        self.next_int() as f64 / 2_147_483_647.0
    }
    pub fn between(&mut self, lo: f64, hi: f64) -> f64 {
        lo + self.unit() * (hi - lo)
    }
    pub fn sign(&mut self) -> f64 {
        if self.unit() < 0.5 { 1.0 } else { -1.0 }
    }
}
