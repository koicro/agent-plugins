//! SQL を構文木にして、個人情報の列の値や `SELECT *` が結果として返らないかを調べる。

use crate::config::Config;
use sqlparser::ast::{
    BinaryOperator, Expr, FunctionArg, FunctionArgExpr, FunctionArguments, GroupByExpr, Select,
    SelectItem, SetExpr, Statement, UnaryOperator, Visit, Visitor, visit_expressions,
};
use sqlparser::dialect::{MySqlDialect, PostgreSqlDialect};
use sqlparser::parser::Parser;
use std::ops::ControlFlow;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Postgres,
    MySql,
}

/// 違反の説明を返す。空なら問題なし。
pub fn check(sql: &str, dialect: Dialect, cfg: &Config) -> Vec<String> {
    let parsed = match dialect {
        Dialect::Postgres => Parser::parse_sql(&PostgreSqlDialect {}, sql),
        Dialect::MySql => Parser::parse_sql(&MySqlDialect {}, sql),
    };
    let statements = match parsed {
        Ok(s) => s,
        Err(e) => {
            return vec![format!(
                "SQL を解析できない。解析できない SQL は検査できないため止める ({e})"
            )];
        }
    };
    let mut out = Vec::new();
    for st in &statements {
        check_statement(st, cfg, &mut out);
    }
    out.dedup();
    out
}

fn check_statement(st: &Statement, cfg: &Config, out: &mut Vec<String>) {
    match st {
        Statement::Query(q) => {
            if let SetExpr::Select(sel) = &*q.body {
                let bounded = q.limit_clause.is_some() || q.fetch.is_some() || sel.top.is_some();
                let grouped =
                    !matches!(&sel.group_by, GroupByExpr::Expressions(v, _) if v.is_empty());
                if !bounded && !grouped && !sel.from.is_empty() && !all_aggregate(&sel.projection) {
                    out.push("LIMIT なしで行を返す。LIMIT で件数を絞る".to_string());
                }
            }
        }
        Statement::Insert(i) => check_items(i.returning.as_deref(), cfg, out),
        Statement::Update(u) => check_items(u.returning.as_deref(), cfg, out),
        Statement::Delete(d) => check_items(d.returning.as_deref(), cfg, out),
        Statement::Explain { statement, .. } => return check_statement(statement, cfg, out),
        Statement::ShowTables { .. }
        | Statement::ShowColumns { .. }
        | Statement::ShowVariable { .. }
        | Statement::ShowVariables { .. }
        | Statement::ShowDatabases { .. }
        | Statement::ShowSchemas { .. }
        | Statement::ShowCreate { .. }
        | Statement::ExplainTable { .. }
        | Statement::Use(_)
        | Statement::Set(_)
        | Statement::StartTransaction { .. }
        | Statement::Commit { .. }
        | Statement::Rollback { .. }
        | Statement::Savepoint { .. } => return,
        Statement::Copy { .. } => {
            out.push("COPY はデータをクライアントへ出力するため、Claude が実行しない".to_string());
            return;
        }
        other => {
            let kind = format!("{other}");
            let head: String = kind
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .join(" ");
            out.push(format!(
                "検査の対象にしていない種類の文 ({head}) は、Claude が実行しない"
            ));
            return;
        }
    }
    let mut v = ProjectionChecker {
        cfg,
        hidden: 0,
        out: Vec::new(),
    };
    let _ = st.visit(&mut v);
    out.extend(v.out);
}

/// SELECT のすべての射影(サブクエリ、CTE、UNION の各枝を含む)を調べる。
/// EXISTS と IN の中は結果として返らないため、調べない。
struct ProjectionChecker<'a> {
    cfg: &'a Config,
    hidden: usize,
    out: Vec<String>,
}

impl Visitor for ProjectionChecker<'_> {
    type Break = ();

    fn pre_visit_expr(&mut self, e: &Expr) -> ControlFlow<()> {
        if matches!(e, Expr::Exists { .. } | Expr::In { .. }) {
            self.hidden += 1;
        }
        ControlFlow::Continue(())
    }

    fn post_visit_expr(&mut self, e: &Expr) -> ControlFlow<()> {
        if matches!(e, Expr::Exists { .. } | Expr::In { .. }) {
            self.hidden -= 1;
        }
        ControlFlow::Continue(())
    }

    fn pre_visit_select(&mut self, s: &Select) -> ControlFlow<()> {
        if self.hidden == 0 {
            check_items(Some(&s.projection), self.cfg, &mut self.out);
        }
        ControlFlow::Continue(())
    }
}

fn check_items(items: Option<&[SelectItem]>, cfg: &Config, out: &mut Vec<String>) {
    for item in items.unwrap_or_default() {
        match item {
            SelectItem::Wildcard(_) | SelectItem::QualifiedWildcard(..) => {
                out.push("SELECT * は個人情報の列を含みうる。必要な列を明示する".to_string())
            }
            SelectItem::UnnamedExpr(e)
            | SelectItem::ExprWithAlias { expr: e, .. }
            | SelectItem::ExprWithAliases { expr: e, .. } => {
                let mut cols = Vec::new();
                leaked(e, cfg, &mut cols);
                for c in cols {
                    out.push(format!(
                        "個人情報の列 `{c}` の値を返す。件数や有無などの導出した値にする"
                    ));
                }
            }
        }
    }
}

const AGGREGATES: &[&str] = &["count", "sum", "avg", "min", "max"];
/// 引数の値そのものは返さず、件数や長さなどを返す関数
const REDUCING: &[&str] = &[
    "count",
    "length",
    "char_length",
    "character_length",
    "octet_length",
    "bit_length",
    "len",
];

fn func_name(f: &sqlparser::ast::Function) -> String {
    f.name
        .to_string()
        .rsplit('.')
        .next()
        .unwrap_or("")
        .trim_matches(['"', '`'])
        .to_ascii_lowercase()
}

fn all_aggregate(items: &[SelectItem]) -> bool {
    !items.is_empty()
        && items.iter().all(|i| match i {
            SelectItem::UnnamedExpr(Expr::Function(f))
            | SelectItem::ExprWithAlias {
                expr: Expr::Function(f),
                ..
            } => AGGREGATES.contains(&func_name(f).as_str()),
            _ => false,
        })
}

/// 式の値として、個人情報の列の値がそのまま(または復元できる形で)返りうる列名を集める。
fn leaked(e: &Expr, cfg: &Config, out: &mut Vec<String>) {
    match e {
        Expr::Identifier(i) => {
            if cfg.is_pii(&i.value) {
                out.push(i.value.clone());
            }
        }
        Expr::CompoundIdentifier(v) => {
            if let Some(i) = v.last()
                && cfg.is_pii(&i.value)
            {
                out.push(i.value.clone());
            }
        }
        Expr::Nested(x) | Expr::Cast { expr: x, .. } => leaked(x, cfg, out),
        Expr::UnaryOp { op, expr } => {
            if !matches!(op, UnaryOperator::Not) {
                leaked(expr, cfg, out);
            }
        }
        Expr::BinaryOp { left, op, right } => {
            if !is_boolean_op(op) {
                leaked(left, cfg, out);
                leaked(right, cfg, out);
            }
        }
        // 真偽値だけを返す式
        Expr::IsNull(_)
        | Expr::IsNotNull(_)
        | Expr::IsTrue(_)
        | Expr::IsNotTrue(_)
        | Expr::IsFalse(_)
        | Expr::IsNotFalse(_)
        | Expr::Like { .. }
        | Expr::ILike { .. }
        | Expr::SimilarTo { .. }
        | Expr::RLike { .. }
        | Expr::Between { .. }
        | Expr::In { .. }
        | Expr::Exists { .. }
        | Expr::Value(_)
        | Expr::Subquery(_) => {}
        Expr::Case {
            conditions,
            else_result,
            ..
        } => {
            for c in conditions {
                leaked(&c.result, cfg, out);
            }
            if let Some(x) = else_result {
                leaked(x, cfg, out);
            }
        }
        Expr::Function(f) => {
            if REDUCING.contains(&func_name(f).as_str()) {
                return;
            }
            if let FunctionArguments::List(l) = &f.args {
                for a in &l.args {
                    match a {
                        FunctionArg::Unnamed(FunctionArgExpr::Expr(x))
                        | FunctionArg::Named {
                            arg: FunctionArgExpr::Expr(x),
                            ..
                        }
                        | FunctionArg::ExprNamed {
                            arg: FunctionArgExpr::Expr(x),
                            ..
                        } => leaked(x, cfg, out),
                        _ => {}
                    }
                }
            }
        }
        // 知らない形の式は、中の列をすべて返りうるものとして扱う
        other => {
            let _ = visit_expressions(other, |x| {
                match x {
                    Expr::Identifier(i) if cfg.is_pii(&i.value) => out.push(i.value.clone()),
                    Expr::CompoundIdentifier(v) => {
                        if let Some(i) = v.last()
                            && cfg.is_pii(&i.value)
                        {
                            out.push(i.value.clone());
                        }
                    }
                    _ => {}
                }
                ControlFlow::<()>::Continue(())
            });
        }
    }
}

fn is_boolean_op(op: &BinaryOperator) -> bool {
    matches!(
        op,
        BinaryOperator::Gt
            | BinaryOperator::Lt
            | BinaryOperator::GtEq
            | BinaryOperator::LtEq
            | BinaryOperator::Eq
            | BinaryOperator::NotEq
            | BinaryOperator::And
            | BinaryOperator::Or
            | BinaryOperator::Xor
    )
}
