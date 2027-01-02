extern crate proc_macro;

use proc_macro::{Delimiter, Group, Ident, Punct, Spacing, Span, TokenStream, TokenTree};

#[proc_macro_attribute]
pub fn test(_args: TokenStream, item: TokenStream) -> TokenStream {
    let original = item.clone();
    let mut tokens: Vec<TokenTree> = item.into_iter().collect();
    let Some(name) = function_name(&tokens) else {
        return original;
    };
    let inner_name = format!("__{name}");
    rename_function(&mut tokens, &inner_name);

    let mut output = TokenStream::new();
    let mut attribute = TokenStream::new();
    attribute.extend([TokenTree::Ident(Ident::new("test", Span::call_site()))]);
    output.extend([
        TokenTree::Punct(Punct::new('#', Spacing::Alone)),
        TokenTree::Group(Group::new(Delimiter::Bracket, attribute)),
        TokenTree::Ident(Ident::new("fn", Span::call_site())),
        TokenTree::Ident(Ident::new(&name, Span::call_site())),
        TokenTree::Group(Group::new(Delimiter::Parenthesis, TokenStream::new())),
        TokenTree::Group(Group::new(Delimiter::Brace, TokenStream::from_iter(tokens))),
    ]);
    output
}

fn function_name(tokens: &[TokenTree]) -> Option<String> {
    let mut after_fn = false;
    for token in tokens {
        if let TokenTree::Ident(ident) = token {
            if after_fn {
                return Some(ident.to_string());
            }
            if ident.to_string() == "fn" {
                after_fn = true;
            }
        }
    }
    None
}

fn rename_function(tokens: &mut [TokenTree], new_name: &str) {
    let mut after_fn = false;
    for token in tokens {
        if let TokenTree::Ident(ident) = token {
            if after_fn {
                let span = ident.span();
                *ident = Ident::new(new_name, span);
                return;
            }
            if ident.to_string() == "fn" {
                after_fn = true;
            }
        }
    }
}
