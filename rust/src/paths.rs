//! 데이터 폴더: 로그인한 Chrome 프로필과 첫 실행 기록. TL_DATA_DIR 로 바꿀 수 있다.
//! (옛 폴더 ~/.local/share/tl 옮기기는 브라우저 연결(3단계)과 함께 옮긴다)
use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("TL_DATA_DIR") {
        return dir.into();
    }
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
    home.join(".local/share/lurkx")
}
