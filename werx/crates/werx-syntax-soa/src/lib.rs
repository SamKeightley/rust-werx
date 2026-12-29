// SPDX-License-Identifier: MIT OR Apache-2.0

//! Cache-packed Structure-of-Arrays (`FlatSyntaxStore`) parser and Set-of-Scopes hygiene engine.

#![forbid(unsafe_code)]

use werx_lexer::{Span, SymbolId, Token, TokenKind};

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
pub struct NodeId(pub u32);

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
#[repr(u8)]
pub enum NodeKind {
    IntLit = 0,
    VarRef = 1,
    Deref = 2,
    BoxAlloc = 3,
    Add = 4,
    Sub = 5,
    EqEq = 6,
    LetStmt = 7,
    ReturnStmt = 8,
    IfExpr = 9,
    Block = 10,
    FnDef = 11,
}

/// Parallel cache-packed arrays representing parsed Rust syntax without heap pointer trees.
#[derive(Default, Debug)]
pub struct FlatSyntaxStore {
    pub kinds: Vec<NodeKind>,
    pub flags: Vec<u8>,
    pub lhs: Vec<u32>,
    pub rhs: Vec<u32>,
    pub extra: Vec<u32>,
    pub spans: Vec<Span>,
    pub node_lists: Vec<NodeId>,
    pub int_pool: Vec<u64>,
    pub params_pool: Vec<SymbolId>,
}

impl FlatSyntaxStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_node(
        &mut self,
        kind: NodeKind,
        flags: u8,
        lhs: u32,
        rhs: u32,
        extra: u32,
        span: Span,
    ) -> NodeId {
        let id = NodeId(self.kinds.len() as u32);
        self.kinds.push(kind);
        self.flags.push(flags);
        self.lhs.push(lhs);
        self.rhs.push(rhs);
        self.extra.push(extra);
        self.spans.push(span);
        id
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct ParseError {
    pub message: &'static str,
    pub span: Span,
}

/// Recursive-descent parser emitting directly into `FlatSyntaxStore`.
pub struct SoaParser<'a> {
    tokens: &'a [Token],
    cursor: usize,
    pub store: FlatSyntaxStore,
}

impl<'a> SoaParser<'a> {
    pub fn new(tokens: &'a [Token]) -> Self {
        Self { tokens, cursor: 0, store: FlatSyntaxStore::new() }
    }

    fn peek(&self) -> Token {
        self.tokens
            .get(self.cursor)
            .copied()
            .unwrap_or(Token { kind: TokenKind::Eof, span: Span { start: 0, end: 0 } })
    }

    fn bump(&mut self) -> Token {
        let t = self.peek();
        if self.cursor < self.tokens.len() {
            self.cursor += 1;
        }
        t
    }

    fn expect(&mut self, expected: TokenKind, msg: &'static str) -> Result<Token, ParseError> {
        let tok = self.peek();
        if tok.kind == expected {
            Ok(self.bump())
        } else {
            Err(ParseError { message: msg, span: tok.span })
        }
    }

    fn expect_ident(&mut self, msg: &'static str) -> Result<(SymbolId, Span), ParseError> {
        let tok = self.peek();
        if let TokenKind::Ident(sym) = tok.kind {
            self.bump();
            Ok((sym, tok.span))
        } else {
            Err(ParseError { message: msg, span: tok.span })
        }
    }

    /// Parses `fn name(p0: Ty, p1: Ty) -> RetTy { ... }` directly into SoA records.
    pub fn parse_fn_def(&mut self) -> Result<NodeId, ParseError> {
        let fn_tok = self.expect(TokenKind::KwFn, "expected `fn`")?;
        let (fn_name, _) = self.expect_ident("expected function name")?;
        self.expect(TokenKind::LParen, "expected `(`")?;

        let params_start = self.store.params_pool.len() as u32;
        while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
            let (param_sym, _) = self.expect_ident("expected parameter name")?;
            self.expect(TokenKind::Colon, "expected `:` after parameter")?;
            let _ = self.expect_ident("expected parameter type")?;
            self.store.params_pool.push(param_sym);
            if self.peek().kind == TokenKind::Comma {
                self.bump();
            } else {
                break;
            }
        }
        let params_len = (self.store.params_pool.len() as u32) - params_start;
        self.expect(TokenKind::RParen, "expected `)`")?;

        if self.peek().kind == TokenKind::Arrow {
            self.bump();
            let _ = self.expect_ident("expected return type")?;
        }

        let body_id = self.parse_block()?;
        let end_span = self.store.spans[body_id.0 as usize].end;
        Ok(self.store.push_node(
            NodeKind::FnDef,
            params_len as u8,
            fn_name.0,
            params_start,
            body_id.0,
            Span { start: fn_tok.span.start, end: end_span },
        ))
    }

    pub fn parse_block(&mut self) -> Result<NodeId, ParseError> {
        let open = self.expect(TokenKind::LBrace, "expected `{`")?;
        let mut local_stmts = Vec::new();
        while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
            local_stmts.push(self.parse_stmt()?);
        }
        let close = self.expect(TokenKind::RBrace, "expected `}`")?;
        let list_start = self.store.node_lists.len() as u32;
        let list_len = local_stmts.len() as u32;
        self.store.node_lists.extend_from_slice(&local_stmts);
        Ok(self.store.push_node(
            NodeKind::Block,
            0,
            list_start,
            list_len,
            0,
            Span { start: open.span.start, end: close.span.end },
        ))
    }

    fn parse_stmt(&mut self) -> Result<NodeId, ParseError> {
        match self.peek().kind {
            TokenKind::KwLet => {
                let start = self.bump().span.start;
                let mut is_mut = 0u8;
                if self.peek().kind == TokenKind::KwMut {
                    self.bump();
                    is_mut = 1;
                }
                let (sym, _) = self.expect_ident("expected variable name in `let`")?;
                self.expect(TokenKind::Eq, "expected `=` in `let`")?;
                let init = self.parse_expr()?;
                let semi = self.expect(TokenKind::Semi, "expected `;` after `let`")?;
                Ok(self.store.push_node(
                    NodeKind::LetStmt,
                    is_mut,
                    sym.0,
                    init.0,
                    0,
                    Span { start, end: semi.span.end },
                ))
            }
            TokenKind::KwReturn => {
                let start = self.bump().span.start;
                let val = self.parse_expr()?;
                let semi = self.expect(TokenKind::Semi, "expected `;` after `return`")?;
                Ok(self.store.push_node(
                    NodeKind::ReturnStmt,
                    0,
                    val.0,
                    0,
                    0,
                    Span { start, end: semi.span.end },
                ))
            }
            TokenKind::KwIf => self.parse_if_expr(),
            _ => {
                let expr = self.parse_expr()?;
                if self.peek().kind == TokenKind::Semi {
                    self.bump();
                }
                Ok(expr)
            }
        }
    }

    fn parse_if_expr(&mut self) -> Result<NodeId, ParseError> {
        let start = self.expect(TokenKind::KwIf, "expected `if`")?.span.start;
        let cond = self.parse_expr()?;
        let then_blk = self.parse_block()?;
        let mut else_id = u32::MAX;
        let mut end = self.store.spans[then_blk.0 as usize].end;
        if self.peek().kind == TokenKind::KwElse {
            self.bump();
            let e_blk = self.parse_block()?;
            end = self.store.spans[e_blk.0 as usize].end;
            else_id = e_blk.0;
        }
        Ok(self.store.push_node(
            NodeKind::IfExpr,
            0,
            cond.0,
            then_blk.0,
            else_id,
            Span { start, end },
        ))
    }

    pub fn parse_expr(&mut self) -> Result<NodeId, ParseError> {
        let mut left = self.parse_add_sub()?;
        while self.peek().kind == TokenKind::EqEq {
            self.bump();
            let right = self.parse_add_sub()?;
            let span = Span {
                start: self.store.spans[left.0 as usize].start,
                end: self.store.spans[right.0 as usize].end,
            };
            left = self.store.push_node(NodeKind::EqEq, 0, left.0, right.0, 0, span);
        }
        Ok(left)
    }

    fn parse_add_sub(&mut self) -> Result<NodeId, ParseError> {
        let mut left = self.parse_unary()?;
        loop {
            let kind = match self.peek().kind {
                TokenKind::Plus => NodeKind::Add,
                TokenKind::Minus => NodeKind::Sub,
                _ => break,
            };
            self.bump();
            let right = self.parse_unary()?;
            let span = Span {
                start: self.store.spans[left.0 as usize].start,
                end: self.store.spans[right.0 as usize].end,
            };
            left = self.store.push_node(kind, 0, left.0, right.0, 0, span);
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<NodeId, ParseError> {
        if self.peek().kind == TokenKind::Star {
            let start = self.bump().span.start;
            let inner = self.parse_unary()?;
            let end = self.store.spans[inner.0 as usize].end;
            return Ok(self.store.push_node(
                NodeKind::Deref,
                0,
                inner.0,
                0,
                0,
                Span { start, end },
            ));
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<NodeId, ParseError> {
        let tok = self.peek();
        match tok.kind {
            TokenKind::IntLit(v) => {
                self.bump();
                let pool_idx = self.store.int_pool.len() as u32;
                self.store.int_pool.push(v);
                Ok(self.store.push_node(NodeKind::IntLit, 0, pool_idx, 0, 0, tok.span))
            }
            TokenKind::Ident(sym) => {
                self.bump();
                Ok(self.store.push_node(NodeKind::VarRef, 0, sym.0, 0, 0, tok.span))
            }
            TokenKind::KwBox => {
                let start = self.bump().span.start;
                self.expect(TokenKind::LParen, "expected `(` after `Box`")?;
                let inner = self.parse_expr()?;
                let end = self.expect(TokenKind::RParen, "expected `)` after `Box` arg")?.span.end;
                Ok(self.store.push_node(
                    NodeKind::BoxAlloc,
                    0,
                    inner.0,
                    0,
                    0,
                    Span { start, end },
                ))
            }
            TokenKind::LParen => {
                self.bump();
                let inner = self.parse_expr()?;
                self.expect(TokenKind::RParen, "expected `)`")?;
                Ok(inner)
            }
            _ => Err(ParseError { message: "expected primary expression", span: tok.span }),
        }
    }
}

// ============================================================================
// Set-of-Scopes Macro Hygiene Engine (Matthew Flatt Maximal-Subset Calculus)
// ============================================================================

#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug)]
pub struct ScopeMark(pub u32);

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
pub struct ScopeSetId(pub u32);

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
pub struct DefId(pub u32);

#[derive(Debug)]
pub struct ScopeInterner {
    marks_pool: Vec<ScopeMark>,
    offsets: Vec<(u32, u16)>,
}

impl Default for ScopeInterner {
    fn default() -> Self {
        Self::new()
    }
}

impl ScopeInterner {
    pub fn new() -> Self {
        Self { marks_pool: Vec::new(), offsets: vec![(0, 0)] }
    }

    pub fn empty_scope(&self) -> ScopeSetId {
        ScopeSetId(0)
    }

    pub fn marks(&self, id: ScopeSetId) -> &[ScopeMark] {
        let (start, len) = self.offsets[id.0 as usize];
        &self.marks_pool[start as usize..(start + u32::from(len)) as usize]
    }

    /// Computes symmetric difference `S (+) {mark}` for macro-expansion hygiene flipping.
    pub fn flip_mark(&mut self, base: ScopeSetId, mark: ScopeMark) -> ScopeSetId {
        let existing = self.marks(base);
        let mut next = Vec::with_capacity(existing.len() + 1);
        match existing.binary_search(&mark) {
            Ok(pos) => {
                next.extend_from_slice(&existing[..pos]);
                next.extend_from_slice(&existing[pos + 1..]);
            }
            Err(pos) => {
                next.extend_from_slice(&existing[..pos]);
                next.push(mark);
                next.extend_from_slice(&existing[pos..]);
            }
        }
        self.intern_sorted(&next)
    }

    pub fn intern_sorted(&mut self, sorted: &[ScopeMark]) -> ScopeSetId {
        for idx in 0..self.offsets.len() {
            let id = ScopeSetId(idx as u32);
            if self.marks(id) == sorted {
                return id;
            }
        }
        let start = self.marks_pool.len() as u32;
        let len = sorted.len() as u16;
        self.marks_pool.extend_from_slice(sorted);
        let id = ScopeSetId(self.offsets.len() as u32);
        self.offsets.push((start, len));
        id
    }

    pub fn is_subset(&self, a: ScopeSetId, b: ScopeSetId) -> bool {
        let (sa, sb) = (self.marks(a), self.marks(b));
        if sa.len() > sb.len() {
            return false;
        }
        let (mut i, mut j) = (0, 0);
        while i < sa.len() && j < sb.len() {
            if sa[i].0 == sb[j].0 {
                i += 1;
                j += 1;
            } else if sa[i].0 > sb[j].0 {
                j += 1;
            } else {
                return false;
            }
        }
        i == sa.len()
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum HygieneLookup {
    Resolved(DefId),
    Unresolved,
    Ambiguous(DefId, DefId),
}

pub fn resolve_hygienic(
    interner: &ScopeInterner,
    candidates: &[(ScopeSetId, DefId)],
    ref_scopes: ScopeSetId,
) -> HygieneLookup {
    let mut best: Option<(ScopeSetId, DefId)> = None;
    let mut challenger: Option<(ScopeSetId, DefId)> = None;

    for &(bind_scopes, def_id) in candidates {
        if !interner.is_subset(bind_scopes, ref_scopes) {
            continue;
        }
        match best {
            None => best = Some((bind_scopes, def_id)),
            Some((best_scopes, best_def)) => {
                if interner.is_subset(best_scopes, bind_scopes) {
                    best = Some((bind_scopes, def_id));
                    if let Some((chal_scopes, _)) = challenger {
                        if interner.is_subset(chal_scopes, bind_scopes) {
                            challenger = None;
                        }
                    }
                } else if !interner.is_subset(bind_scopes, best_scopes) && def_id != best_def {
                    challenger = Some((bind_scopes, def_id));
                }
            }
        }
    }

    match (best, challenger) {
        (None, _) => HygieneLookup::Unresolved,
        (Some((_, def)), None) => HygieneLookup::Resolved(def),
        (Some((_, d1)), Some((_, d2))) => HygieneLookup::Ambiguous(d1, d2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use werx_lexer::{lex_source, SymbolInterner};

    #[test]
    fn parses_function_into_flat_soa_buffers() {
        let src = r#"
            fn compute(a: u64, b: u64) -> u64 {
                let tmp = Box(a + b);
                if a == b {
                    return *tmp + 1;
                } else {
                    return *tmp - 1;
                }
            }
        "#;
        let mut syms = SymbolInterner::new();
        let toks = lex_source(src, &mut syms);
        let mut parser = SoaParser::new(&toks);
        let fn_id = parser.parse_fn_def().expect("valid function");
        assert_eq!(parser.store.kinds[fn_id.0 as usize], NodeKind::FnDef);
        assert_eq!(parser.store.flags[fn_id.0 as usize], 2); // 2 parameters
        assert!(parser.store.kinds.contains(&NodeKind::BoxAlloc));
        assert!(parser.store.kinds.contains(&NodeKind::IfExpr));
    }

    #[test]
    fn stress_hygiene_nested_macro_expansions_and_ambiguity_trap() {
        let mut scopes = ScopeInterner::new();
        let caller = scopes.flip_mark(scopes.empty_scope(), ScopeMark(1));

        // Simulate 32 nested `macro_rules!` expansions introducing local `tmp` bindings
        let mut cur = caller;
        let mut bindings = vec![(caller, DefId(100))];
        for step in 2..34 {
            cur = scopes.flip_mark(cur, ScopeMark(step));
            bindings.push((cur, DefId(100 + step)));
        }

        // Caller's passed-in `$ident` still carries only `{1}`, so it resolves to `DefId(100)`!
        assert_eq!(resolve_hygienic(&scopes, &bindings, caller), HygieneLookup::Resolved(DefId(100)));
        // Deepest template reference resolves to `DefId(133)` without capturing caller!
        assert_eq!(resolve_hygienic(&scopes, &bindings, cur), HygieneLookup::Resolved(DefId(133)));

        // Deliberate incomparable subset ambiguity `{1, 2}` vs `{1, 3}` for reference `{1, 2, 3}`
        let s12 = scopes.intern_sorted(&[ScopeMark(1), ScopeMark(2)]);
        let s13 = scopes.intern_sorted(&[ScopeMark(1), ScopeMark(3)]);
        let s123 = scopes.intern_sorted(&[ScopeMark(1), ScopeMark(2), ScopeMark(3)]);
        let ambig_cands = [(s12, DefId(1)), (s13, DefId(2))];
        assert_eq!(
            resolve_hygienic(&scopes, &ambig_cands, s123),
            HygieneLookup::Ambiguous(DefId(1), DefId(2))
        );
    }
}
