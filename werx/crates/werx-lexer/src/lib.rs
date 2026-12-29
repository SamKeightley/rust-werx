// SPDX-License-Identifier: MIT OR Apache-2.0

//! Chunked UTF-8 lexical scanner and deterministic symbol interner for `werx`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug)]
pub struct SymbolId(pub u32);

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

/// Deterministic symbol interner backed by `BTreeMap` to avoid hash-seed variance across hosts.
#[derive(Default, Debug)]
pub struct SymbolInterner {
    by_name: BTreeMap<String, SymbolId>,
    strings: Vec<String>,
}

impl SymbolInterner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn intern(&mut self, text: &str) -> SymbolId {
        if let Some(&id) = self.by_name.get(text) {
            return id;
        }
        let id = SymbolId(self.strings.len() as u32);
        let owned = text.to_owned();
        self.strings.push(owned.clone());
        self.by_name.insert(owned, id);
        id
    }

    pub fn resolve(&self, id: SymbolId) -> Option<&str> {
        self.strings.get(id.0 as usize).map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.strings.len()
    }

    pub fn is_empty(&self) -> bool {
        self.strings.is_empty()
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum TokenKind {
    KwFn,
    KwLet,
    KwMut,
    KwIf,
    KwElse,
    KwReturn,
    KwBox,
    Ident(SymbolId),
    IntLit(u64),
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Colon,
    Semi,
    Comma,
    Arrow,
    Eq,
    EqEq,
    Plus,
    Minus,
    Amp,
    Star,
    Dot,
    Eof,
    Unknown(u8),
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

#[inline]
fn is_ascii_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

#[inline]
fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

#[inline]
fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Scans `src` in 32-byte fast whitespace blocks and emits a flat `Vec<Token>`.
pub fn lex_source(src: &str, interner: &mut SymbolInterner) -> Vec<Token> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut pos: usize = 0;
    let mut tokens = Vec::with_capacity(len / 4 + 2);

    while pos < len {
        // Fast 32-byte block skip over pure ASCII whitespace runs (portable auto-vectorizable).
        while pos + 32 <= len {
            let chunk = &bytes[pos..pos + 32];
            if chunk.iter().all(|&b| is_ascii_ws(b)) {
                pos += 32;
            } else {
                break;
            }
        }
        while pos < len && is_ascii_ws(bytes[pos]) {
            pos += 1;
        }
        if pos >= len {
            break;
        }

        // Line comments: `// ...`
        if pos + 1 < len && bytes[pos] == b'/' && bytes[pos + 1] == b'/' {
            pos += 2;
            while pos < len && bytes[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }

        // Nested block comments: `/* ... */` (matching Rust nested block comment grammar)
        if pos + 1 < len && bytes[pos] == b'/' && bytes[pos + 1] == b'*' {
            pos += 2;
            let mut depth: u32 = 1;
            while pos + 1 < len && depth > 0 {
                if bytes[pos] == b'/' && bytes[pos + 1] == b'*' {
                    depth += 1;
                    pos += 2;
                } else if bytes[pos] == b'*' && bytes[pos + 1] == b'/' {
                    depth -= 1;
                    pos += 2;
                } else {
                    pos += 1;
                }
            }
            if depth > 0 {
                pos = len;
            }
            continue;
        }

        let start = pos;
        let b = bytes[pos];

        if is_ident_start(b) {
            pos += 1;
            while pos < len && is_ident_continue(bytes[pos]) {
                pos += 1;
            }
            let slice = &src[start..pos];
            let kind = match slice {
                "fn" => TokenKind::KwFn,
                "let" => TokenKind::KwLet,
                "mut" => TokenKind::KwMut,
                "if" => TokenKind::KwIf,
                "else" => TokenKind::KwElse,
                "return" => TokenKind::KwReturn,
                "Box" => TokenKind::KwBox,
                _ => TokenKind::Ident(interner.intern(slice)),
            };
            tokens.push(Token {
                kind,
                span: Span { start: start as u32, end: pos as u32 },
            });
            continue;
        }

        if b.is_ascii_digit() {
            let mut val: u64 = 0;
            while pos < len && (bytes[pos].is_ascii_digit() || bytes[pos] == b'_') {
                let d = bytes[pos];
                if d != b'_' {
                    val = val
                        .saturating_mul(10)
                        .saturating_add(u64::from(d - b'0'));
                }
                pos += 1;
            }
            tokens.push(Token {
                kind: TokenKind::IntLit(val),
                span: Span { start: start as u32, end: pos as u32 },
            });
            continue;
        }

        // Two-byte operators
        if pos + 1 < len {
            let two = (b, bytes[pos + 1]);
            let matched = match two {
                (b'-', b'>') => Some(TokenKind::Arrow),
                (b'=', b'=') => Some(TokenKind::EqEq),
                _ => None,
            };
            if let Some(kind) = matched {
                pos += 2;
                tokens.push(Token {
                    kind,
                    span: Span { start: start as u32, end: pos as u32 },
                });
                continue;
            }
        }

        pos += 1;
        let kind = match b {
            b'(' => TokenKind::LParen,
            b')' => TokenKind::RParen,
            b'{' => TokenKind::LBrace,
            b'}' => TokenKind::RBrace,
            b'[' => TokenKind::LBracket,
            b']' => TokenKind::RBracket,
            b':' => TokenKind::Colon,
            b';' => TokenKind::Semi,
            b',' => TokenKind::Comma,
            b'=' => TokenKind::Eq,
            b'+' => TokenKind::Plus,
            b'-' => TokenKind::Minus,
            b'&' => TokenKind::Amp,
            b'*' => TokenKind::Star,
            b'.' => TokenKind::Dot,
            other => TokenKind::Unknown(other),
        };
        tokens.push(Token {
            kind,
            span: Span { start: start as u32, end: pos as u32 },
        });
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        span: Span { start: len as u32, end: len as u32 },
    });
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexes_nested_comments_and_keywords_deterministically() {
        let src = r#"
            /* outer /* nested comment */ still outer */
            fn add_box(x: u64) -> u64 {
                // line comment
                let mut b = Box(x + 1_000);
                return *b;
            }
        "#;
        let mut interner = SymbolInterner::new();
        let toks = lex_source(src, &mut interner);
        assert_eq!(toks[0].kind, TokenKind::KwFn);
        assert!(matches!(toks[1].kind, TokenKind::Ident(_)));
        assert!(toks.iter().any(|t| t.kind == TokenKind::IntLit(1000)));
        assert_eq!(toks.last().map(|t| t.kind), Some(TokenKind::Eof));
    }

    #[test]
    fn stress_lexes_thousand_functions_with_stable_symbol_ids() {
        let mut src = String::with_capacity(64 * 1024);
        for i in 0..1000 {
            src.push_str("                                    "); // >32-byte ws block
            src.push_str(&format!("fn worker_{i}(arg_x: u64) -> u64 {{ return arg_x + {i}; }}\n"));
        }
        let mut interner_a = SymbolInterner::new();
        let mut interner_b = SymbolInterner::new();
        let toks_a = lex_source(&src, &mut interner_a);
        let toks_b = lex_source(&src, &mut interner_b);
        assert_eq!(toks_a, toks_b);
        // 1000 unique `worker_i` names + `arg_x` + `u64` = 1002 interned symbols
        assert_eq!(interner_a.len(), 1002);
    }
}
