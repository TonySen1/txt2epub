//! 取消令牌：进程级标记 + 任务级令牌，转换过程中可随时中止。
//!
//! 只依赖 `std`，GUI 线程调用 [`cancel_all`] 即可让正在写出的 EPUB 提前停手。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

static GLOBAL: AtomicBool = AtomicBool::new(false);

/// 进程级取消标记是否已被置位。
pub fn is_cancelled() -> bool {
    GLOBAL.load(Ordering::Relaxed)
}

/// 请求取消所有正在进行的转换。
pub fn cancel_all() {
    GLOBAL.store(true, Ordering::Relaxed);
}

/// 复位进程级标记，供下一次转换使用。
pub fn reset() {
    GLOBAL.store(false, Ordering::Relaxed);
}

/// 新建一个取消令牌。
pub fn token() -> Token {
    Token::new()
}

/// 单个转换任务的取消令牌；同时受进程级标记控制。
#[derive(Debug, Clone, Default)]
pub struct Token(Arc<AtomicBool>);

impl Token {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    /// 取消本任务。
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// 本任务或进程级标记任一置位即返回 true。
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed) || is_cancelled()
    }

    /// 复位本任务与进程级标记。
    pub fn reset(&self) {
        self.0.store(false, Ordering::Relaxed);
        reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_and_global_flags() {
        reset();
        let first = token();
        assert!(!first.is_cancelled());
        first.cancel();
        assert!(first.is_cancelled());

        let other = token();
        assert!(!other.is_cancelled());
        cancel_all();
        assert!(other.is_cancelled());
        assert!(is_cancelled());
        reset();
        assert!(!other.is_cancelled());
    }
}