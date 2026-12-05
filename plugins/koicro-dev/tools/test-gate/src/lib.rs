//! PR で変更した実装が、テストで確かめられていることを検査する。
//!
//! 言語に依存しない部分(差分、lcov、JUnit XML の読み取りと判定)と、言語ごとのアダプタ
//! (ミューテーションテストの道具の呼び出し)に分かれる。

pub mod adapters;
pub mod config;
pub mod coverage;
pub mod diff;
pub mod git;
pub mod junit;
pub mod lcov;
pub mod mutants;
pub mod push;
pub mod red;
pub mod scope;
