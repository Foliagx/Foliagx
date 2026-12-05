mod assist;
mod buffer;
mod compile;
mod project;
mod sync;
mod syntax;

pub use assist::{
    BibEntry, Completion, StructureNode, Symbol, command_completions, parse_bib, structure, symbols,
};
pub use buffer::{BufferError, TextBuffer};
pub use compile::{CompileError, CompileResult, compile, parse_log};
pub use project::{ProjectGraph, discover, includes};
pub use sync::{
    Artifact, PdfLocation, SourceLocation, ViewState, forward_search, inverse_search,
    normalize_text, preserve_view_state,
};
pub use syntax::{FoldRange, SyntaxToken, TokenKind, fold_ranges, matching_bracket, tokenize};
