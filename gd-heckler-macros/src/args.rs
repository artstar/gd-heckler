use proc_macro2::Span;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::{Attribute, Expr, ExprLit, Ident, Lit, LitStr, Meta, Token, UnOp, bracketed};

/// Whether and why a test is ignored/skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IgnoreSpec {
    No,
    Yes,
    YesWithReason(String),
}

/// Whether a test is expected to panic, and optionally with a substring match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShouldPanic {
    No,
    Yes,
    YesWithMessage(String),
}

/// Parsed and validated configuration for a `#[gdtest]` test function.
#[derive(Debug, Clone, PartialEq)]
pub struct GdTestArgs {
    pub focused: bool,
    pub ignored: IgnoreSpec,
    pub should_panic: ShouldPanic,
    pub scene: Option<String>,
    pub tags: Vec<String>,
    pub timeout_secs: Option<f64>,
    pub allow_orphans: bool,
}

/// Intermediate representation that keeps spans for accurate diagnostics while merging
/// `#[gdtest(...)]` arguments with standard Rust test attributes (`#[ignore]`, `#[should_panic]`).
#[derive(Default)]
pub struct RawGdTestArgs {
    focus_span: Option<Span>,
    ignore: Option<(IgnoreSpec, Span)>,
    should_panic: Option<(ShouldPanic, Span)>,
    scene: Option<(String, Span)>,
    tags: Vec<String>,
    timeout_secs: Option<(f64, Span)>,
    allow_orphans_span: Option<Span>,
}

impl Parse for RawGdTestArgs {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let mut args = RawGdTestArgs::default();

        while !input.is_empty() {
            let key: Ident = input.parse()?;
            let key_str = key.to_string();

            match key_str.as_str() {
                "focus" => {
                    if input.peek(Token![=]) || input.peek(syn::token::Paren) {
                        return Err(syn::Error::new(
                            key.span(),
                            "`focus` is a flag and does not take a value",
                        ));
                    }
                    if args.focus_span.is_some() {
                        return Err(syn::Error::new(key.span(), "duplicate `focus` argument"));
                    }
                    args.focus_span = Some(key.span());
                }
                "skip" | "ignore" => {
                    if args.ignore.is_some() {
                        return Err(syn::Error::new(
                            key.span(),
                            "duplicate `ignore`/`skip` argument",
                        ));
                    }
                    if input.peek(Token![=]) {
                        let _eq: Token![=] = input.parse()?;
                        let reason: LitStr = input.parse()?;
                        args.ignore = Some((IgnoreSpec::YesWithReason(reason.value()), key.span()));
                    } else if input.peek(syn::token::Paren) {
                        return Err(syn::Error::new(
                            key.span(),
                            format!("expected `{key_str}` or `{key_str} = \"reason\"`"),
                        ));
                    } else {
                        args.ignore = Some((IgnoreSpec::Yes, key.span()));
                    }
                }
                "should_panic" => {
                    if args.should_panic.is_some() {
                        return Err(syn::Error::new(
                            key.span(),
                            "duplicate `should_panic` argument",
                        ));
                    }
                    if input.peek(Token![=]) {
                        let _eq: Token![=] = input.parse()?;
                        let expected: LitStr = input.parse()?;
                        args.should_panic =
                            Some((ShouldPanic::YesWithMessage(expected.value()), key.span()));
                    } else if input.peek(syn::token::Paren) {
                        return Err(syn::Error::new(
                            key.span(),
                            "expected `should_panic` or `should_panic = \"expected\"`",
                        ));
                    } else {
                        args.should_panic = Some((ShouldPanic::Yes, key.span()));
                    }
                }
                "scene" => {
                    if args.scene.is_some() {
                        return Err(syn::Error::new(key.span(), "duplicate `scene` argument"));
                    }
                    let _eq: Token![=] = input.parse()?;
                    let lit: LitStr = input.parse()?;
                    let value = lit.value();
                    if !value.starts_with("res://") && !value.starts_with("uid://") {
                        return Err(syn::Error::new(
                            lit.span(),
                            "`scene` must start with `res://` or `uid://`",
                        ));
                    }
                    args.scene = Some((value, key.span()));
                }
                "tag" => {
                    let _eq: Token![=] = input.parse()?;
                    let lit: LitStr = input.parse()?;
                    args.tags.push(lit.value());
                }
                "tags" => {
                    let _eq: Token![=] = input.parse()?;
                    let content;
                    bracketed!(content in input);
                    let list = Punctuated::<LitStr, Token![,]>::parse_terminated(&content)?;
                    for lit in list {
                        args.tags.push(lit.value());
                    }
                }
                "timeout" => {
                    if args.timeout_secs.is_some() {
                        return Err(syn::Error::new(key.span(), "duplicate `timeout` argument"));
                    }
                    let _eq: Token![=] = input.parse()?;
                    let expr: Expr = input.parse()?;
                    let secs = parse_positive_timeout(&expr)?;
                    args.timeout_secs = Some((secs, key.span()));
                }
                "allow_orphans" => {
                    if input.peek(Token![=]) || input.peek(syn::token::Paren) {
                        return Err(syn::Error::new(
                            key.span(),
                            "`allow_orphans` is a flag and does not take a value",
                        ));
                    }
                    if args.allow_orphans_span.is_some() {
                        return Err(syn::Error::new(
                            key.span(),
                            "duplicate `allow_orphans` argument",
                        ));
                    }
                    args.allow_orphans_span = Some(key.span());
                }
                _ => {
                    return Err(syn::Error::new(
                        key.span(),
                        format!(
                            "unknown `#[gdtest]` argument `{key_str}`; expected one of: \
                             `focus`, `skip`, `ignore`, `should_panic`, `scene`, `tag`, `tags`, \
                             `timeout`, `allow_orphans`"
                        ),
                    ));
                }
            }

            if !input.is_empty() {
                let _comma: Token![,] = input.parse()?;
            }
        }

        Ok(args)
    }
}

fn parse_positive_timeout(expr: &Expr) -> syn::Result<f64> {
    match expr {
        Expr::Lit(ExprLit { lit, .. }) => match lit {
            Lit::Float(f) => {
                let value: f64 = f.base10_parse()?;
                if !value.is_finite() || value <= 0.0 {
                    return Err(syn::Error::new_spanned(
                        lit,
                        "`timeout` must be a positive finite number (> 0)",
                    ));
                }
                Ok(value)
            }
            Lit::Int(i) => {
                let value: u64 = i.base10_parse()?;
                if value == 0 {
                    return Err(syn::Error::new_spanned(
                        lit,
                        "`timeout` must be a positive number (> 0)",
                    ));
                }
                Ok(value as f64)
            }
            _ => Err(syn::Error::new_spanned(
                lit,
                "`timeout` must be a positive float or integer literal (e.g. `timeout = 5.0` or `timeout = 5`)",
            )),
        },
        Expr::Unary(u) if matches!(u.op, UnOp::Neg(_)) => Err(syn::Error::new_spanned(
            expr,
            "`timeout` must be a positive number (> 0)",
        )),
        _ => Err(syn::Error::new_spanned(
            expr,
            "`timeout` must be a positive float or integer literal (e.g. `timeout = 5.0` or `timeout = 5`)",
        )),
    }
}

/// Result of extracting standard Rust test attributes (`#[ignore]`, `#[should_panic]`)
/// and `#[cfg(...)]` attributes from a test function.
pub struct ProcessedAttrs {
    pub args: GdTestArgs,
    pub kept_attrs: Vec<Attribute>,
    pub cfg_attrs: Vec<Attribute>,
}

impl RawGdTestArgs {
    /// Merge standard Rust test attributes from `attrs` into these parsed `#[gdtest(...)]`
    /// arguments, stripping `#[ignore]` and `#[should_panic]`, preserving all other attributes,
    /// and collecting any `#[cfg(...)]` attributes for the registration block.
    pub fn merge_fn_attrs(mut self, attrs: Vec<Attribute>) -> syn::Result<ProcessedAttrs> {
        let mut kept_attrs = Vec::with_capacity(attrs.len());
        let mut cfg_attrs = Vec::new();

        for attr in attrs {
            if matches!(attr.style, syn::AttrStyle::Outer) {
                if attr.path().is_ident("ignore") {
                    if self.ignore.is_some() {
                        return Err(syn::Error::new_spanned(
                            &attr,
                            "duplicate `ignore`/`skip` specification",
                        ));
                    }
                    let spec = parse_ignore_attr(&attr)?;
                    self.ignore = Some((spec, attr.path().span()));
                    continue;
                }

                if attr.path().is_ident("should_panic") {
                    if self.should_panic.is_some() {
                        return Err(syn::Error::new_spanned(
                            &attr,
                            "duplicate `should_panic` specification",
                        ));
                    }
                    let spec = parse_should_panic_attr(&attr)?;
                    self.should_panic = Some((spec, attr.path().span()));
                    continue;
                }

                if attr.path().is_ident("cfg") {
                    cfg_attrs.push(attr.clone());
                }
            }
            kept_attrs.push(attr);
        }

        if let (Some(_focus_span), Some((_, ignore_span))) = (self.focus_span, &self.ignore) {
            return Err(syn::Error::new(
                *ignore_span,
                "`focus` cannot be combined with `ignore` or `skip`",
            ));
        }

        Ok(ProcessedAttrs {
            args: GdTestArgs {
                focused: self.focus_span.is_some(),
                ignored: self.ignore.map_or(IgnoreSpec::No, |(spec, _)| spec),
                should_panic: self.should_panic.map_or(ShouldPanic::No, |(spec, _)| spec),
                scene: self.scene.map(|(s, _)| s),
                tags: self.tags,
                timeout_secs: self.timeout_secs.map(|(t, _)| t),
                allow_orphans: self.allow_orphans_span.is_some(),
            },
            kept_attrs,
            cfg_attrs,
        })
    }
}

fn parse_ignore_attr(attr: &Attribute) -> syn::Result<IgnoreSpec> {
    match &attr.meta {
        Meta::Path(_) => Ok(IgnoreSpec::Yes),
        Meta::NameValue(nv) => match &nv.value {
            Expr::Lit(ExprLit {
                lit: Lit::Str(s), ..
            }) => Ok(IgnoreSpec::YesWithReason(s.value())),
            other => Err(syn::Error::new_spanned(
                other,
                "`#[ignore = ...]` expects a string literal reason",
            )),
        },
        Meta::List(_) => Err(syn::Error::new_spanned(
            attr,
            "expected `#[ignore]` or `#[ignore = \"reason\"]`",
        )),
    }
}

fn parse_should_panic_attr(attr: &Attribute) -> syn::Result<ShouldPanic> {
    match &attr.meta {
        Meta::Path(_) => Ok(ShouldPanic::Yes),
        Meta::List(list) => {
            let mut expected: Option<String> = None;
            list.parse_nested_meta(|meta| {
                if meta.path.is_ident("expected") {
                    if expected.is_some() {
                        return Err(meta.error("duplicate `expected` in `#[should_panic]`"));
                    }
                    let value = meta.value()?;
                    let lit: LitStr = value.parse()?;
                    expected = Some(lit.value());
                    Ok(())
                } else {
                    Err(meta.error("expected `#[should_panic(expected = \"...\")]`"))
                }
            })?;
            match expected {
                Some(msg) => Ok(ShouldPanic::YesWithMessage(msg)),
                None => Err(syn::Error::new_spanned(
                    attr,
                    "expected `#[should_panic(expected = \"...\")]`",
                )),
            }
        }
        Meta::NameValue(_) => Err(syn::Error::new_spanned(
            attr,
            "expected `#[should_panic]` or `#[should_panic(expected = \"...\")]`",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quote::quote;
    use syn::ItemFn;

    fn parse_only(tokens: proc_macro2::TokenStream) -> syn::Result<GdTestArgs> {
        let raw: RawGdTestArgs = syn::parse2(tokens)?;
        Ok(raw.merge_fn_attrs(Vec::new())?.args)
    }

    fn parse_with_fn(
        attr_tokens: proc_macro2::TokenStream,
        fn_tokens: proc_macro2::TokenStream,
    ) -> syn::Result<ProcessedAttrs> {
        let raw: RawGdTestArgs = syn::parse2(attr_tokens)?;
        let item_fn: ItemFn = syn::parse2(fn_tokens)?;
        raw.merge_fn_attrs(item_fn.attrs)
    }

    #[test]
    fn empty_args_defaults() {
        let args = parse_only(quote! {}).unwrap();
        assert_eq!(
            args,
            GdTestArgs {
                focused: false,
                ignored: IgnoreSpec::No,
                should_panic: ShouldPanic::No,
                scene: None,
                tags: Vec::new(),
                timeout_secs: None,
                allow_orphans: false,
            }
        );
    }

    #[test]
    fn parses_allow_orphans_flag() {
        let args = parse_only(quote! { allow_orphans }).unwrap();
        assert!(args.allow_orphans);
    }

    #[test]
    fn parses_tags_combinations_in_order() {
        let args = parse_only(quote! {
            tag = "a",
            tags = ["b", "c"],
            tags = [],
            tag = "d",
        })
        .unwrap();
        assert_eq!(args.tags, vec!["a", "b", "c", "d"]);
    }

    #[test]
    fn parses_float_and_int_timeouts() {
        assert_eq!(
            parse_only(quote! { timeout = 5 }).unwrap().timeout_secs,
            Some(5.0)
        );
        assert_eq!(
            parse_only(quote! { timeout = 0.25 }).unwrap().timeout_secs,
            Some(0.25)
        );
        assert_eq!(
            parse_only(quote! { timeout = 1e2 }).unwrap().timeout_secs,
            Some(100.0)
        );
    }

    #[test]
    fn rejects_malformed_args() {
        assert!(parse_only(quote! { focus(1) }).is_err());
        assert!(parse_only(quote! { skip("r") }).is_err());
        assert!(parse_only(quote! { ignore("r") }).is_err());
        assert!(parse_only(quote! { should_panic(expected = "x") }).is_err());
        assert!(parse_only(quote! { scene = 123 }).is_err());
        assert!(parse_only(quote! { scene = "" }).is_err());
        assert!(parse_only(quote! { scene = "http://example.com" }).is_err());
        assert!(parse_only(quote! { tag = 123 }).is_err());
        assert!(parse_only(quote! { tags = "nope" }).is_err());
        assert!(parse_only(quote! { tags = [123] }).is_err());
        assert!(parse_only(quote! { timeout = 1e999 }).is_err());
        assert!(parse_only(quote! { timeout = foo }).is_err());
        assert!(parse_only(quote! { allow_orphans = true }).is_err());
        assert!(parse_only(quote! { allow_orphans(1) }).is_err());
        assert!(parse_only(quote! { allow_orphans, allow_orphans }).is_err());
    }

    #[test]
    fn rejects_malformed_std_test_attrs() {
        assert!(parse_with_fn(quote! {}, quote! { #[ignore = 123] fn f() {} }).is_err());
        assert!(parse_with_fn(quote! {}, quote! { #[should_panic = "msg"] fn f() {} }).is_err());
        assert!(parse_with_fn(quote! {}, quote! { #[should_panic()] fn f() {} }).is_err());
        assert!(
            parse_with_fn(
                quote! {},
                quote! { #[should_panic(expected = "a", expected = "b")] fn f() {} }
            )
            .is_err()
        );
        assert!(
            parse_with_fn(
                quote! {},
                quote! { #[should_panic(expected = 123)] fn f() {} }
            )
            .is_err()
        );
    }

    #[test]
    fn inner_cfg_is_not_copied_to_outer_const() {
        let processed = parse_with_fn(
            quote! {},
            quote! {
                #[cfg(feature = "outer")]
                fn f() {
                    #![allow(unused)]
                    #![cfg(feature = "inner")]
                }
            },
        )
        .unwrap();
        assert_eq!(processed.cfg_attrs.len(), 1);
        assert_eq!(processed.kept_attrs.len(), 3);
    }
}
