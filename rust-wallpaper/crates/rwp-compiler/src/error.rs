use std::fmt;

#[derive(Debug, Clone)]
pub enum CompileError {
    /// Người dùng bấm Hủy.
    Cancelled,
    /// Codec/định dạng mà Windows Media Foundation không giải mã được.
    Unsupported(String),
    /// Lỗi trong lúc đọc/giải mã video.
    Media(String),
    Io(String),
    DiskSpace { needed: u64, free: u64 },
    NoFrames,
}

/// Gợi ý thân thiện khi Windows báo thiếu bộ giải mã (vd. 0xC00D5212 = MF_E_TOPO_CODEC_NOT_FOUND).
fn codec_hint(s: &str) -> Option<&'static str> {
    let u = s.to_ascii_uppercase();
    if u.contains("C00D5212") {
        Some(
            " — máy đang thiếu bộ giải mã cho định dạng của video này (HEVC, AV1 hoặc VP9). \
             Hãy cài HEVC Video Extensions, AV1 Video Extension và VP9 Video Extensions từ Microsoft Store \
             rồi thử lại.",
        )
    } else if u.contains("C00D36B4") || u.contains("C00D36B5") || u.contains("C00D36C4") || u.contains("800700C1") {
        Some(
            " — video có thể dùng định dạng/mã hóa mà Windows chưa hỗ trợ. \
             Hãy thử đổi sang MP4 (H.264) hoặc cài thêm bộ giải mã HEVC / AV1 / VP9 từ Microsoft Store.",
        )
    } else {
        None
    }
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CompileError::Cancelled => write!(f, "Đã hủy chuyển đổi"),
            CompileError::Unsupported(s) => {
                write!(f, "Video không được hỗ trợ: {s}")?;
                if let Some(h) = codec_hint(s) {
                    write!(f, "{h}")?;
                }
                Ok(())
            }
            CompileError::Media(s) => {
                write!(f, "Lỗi đọc video: {s}")?;
                if let Some(h) = codec_hint(s) {
                    write!(f, "{h}")?;
                }
                Ok(())
            }
            CompileError::Io(s) => write!(f, "Lỗi ghi tệp: {s}"),
            CompileError::DiskSpace { needed, free } => write!(
                f,
                "Không đủ dung lượng ổ đĩa: cần khoảng {:.1} GB, còn trống {:.1} GB",
                *needed as f64 / 1e9,
                *free as f64 / 1e9
            ),
            CompileError::NoFrames => write!(f, "Video không có khung hình nào để chuyển đổi"),
        }
    }
}

impl std::error::Error for CompileError {}

impl From<std::io::Error> for CompileError {
    fn from(e: std::io::Error) -> Self {
        CompileError::Io(e.to_string())
    }
}
