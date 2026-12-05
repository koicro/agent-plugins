//! 言語ごとのミューテーションテストの道具のアダプタ。

pub mod cargo_mutants;
pub mod mutmut;

use std::path::Path;

use crate::config::MutantsTool;
use crate::mutants::Adapter;

pub fn for_tool(tool: MutantsTool, project: &Path) -> Box<dyn Adapter> {
    match tool {
        MutantsTool::CargoMutants => Box::new(cargo_mutants::CargoMutants::new(project)),
        MutantsTool::Mutmut => Box::new(mutmut::Mutmut::new(project)),
    }
}
