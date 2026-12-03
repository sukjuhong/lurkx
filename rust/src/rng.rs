//! 시드가 같으면 늘 같은 순서로 나오는 난수 (mulberry32). TS 버전(demo.ts 의 seededRng)과 같은 값을 낸다.
//! 데모 데이터와 보스 화면의 가짜 로그에만 쓴다 (보안용 아님).
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Rng(seed)
    }

    /// 지금 시각으로 시드를 정한다
    pub fn from_time() -> Self {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        Rng(nanos as u32 ^ (nanos >> 32) as u32)
    }

    /// [0, 1)
    pub fn float(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }

    /// [min, max] 정수
    pub fn int(&mut self, min: i64, max: i64) -> i64 {
        min + (self.float() * (max - min + 1) as f64).floor() as i64
    }

    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[(self.float() * xs.len() as f64).floor() as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_as_typescript_mulberry32() {
        // node -e 'seededRng(1)' 로 뽑은 처음 세 값
        let mut r = Rng::new(1);
        let got: Vec<f64> = (0..3).map(|_| r.float()).collect();
        assert_eq!(got, [0.6270739405881613, 0.002735721180215478, 0.5274470399599522]);
    }
}
