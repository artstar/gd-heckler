use proc_macro2::TokenStream;
use quote::{quote, quote_spanned};
use syn::ext::IdentExt;
use syn::{FnArg, ItemFn, Signature, Type};

use crate::args::{IgnoreSpec, RawGdTestArgs, ShouldPanic};

/// How the `TestContext` parameter is passed to the user's test function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParamMode {
    None,
    Owned,
    Ref,
    MutRef,
}

/// Expand `#[gdtest(...)]` on a function item.
pub fn expand_gdtest(attr: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    let raw_args: RawGdTestArgs = syn::parse2(attr)?;
    let mut item_fn: ItemFn = syn::parse2(item)?;

    let param_mode = validate_signature(&item_fn.sig)?;
    let processed = raw_args.merge_fn_attrs(std::mem::take(&mut item_fn.attrs))?;
    item_fn.attrs = processed.kept_attrs;

    let args = processed.args;
    let cfg_attrs = processed.cfg_attrs;

    let fn_ident = &item_fn.sig.ident;
    let name_str = fn_ident.unraw().to_string();
    let is_async = item_fn.sig.asyncness.is_some();

    let call_arg = match param_mode {
        ParamMode::None => quote! {},
        ParamMode::Owned => quote! { __ctx },
        ParamMode::Ref => quote! { &__ctx },
        ParamMode::MutRef => quote! { &mut __ctx },
    };

    let wrapper = if is_async {
        quote! {
            #[allow(unused_variables, unused_mut)]
            fn __gd_heckler_wrapper(
                mut __ctx: ::gd_heckler::__private::TestContext
            ) -> ::std::pin::Pin<::std::boxed::Box<dyn ::std::future::Future<Output = ::std::result::Result<(), ::std::string::String>> + 'static>> {
                ::std::boxed::Box::pin(async move {
                    let __res = #fn_ident(#call_arg).await;
                    ::gd_heckler::__private::IntoTestResult::into_test_result(__res)
                })
            }
        }
    } else {
        quote! {
            #[allow(unused_variables, unused_mut)]
            fn __gd_heckler_wrapper(
                mut __ctx: ::gd_heckler::__private::TestContext
            ) -> ::std::result::Result<(), ::std::string::String> {
                let __res = #fn_ident(#call_arg);
                ::gd_heckler::__private::IntoTestResult::into_test_result(__res)
            }
        }
    };

    let variant = if is_async {
        quote! { Async }
    } else {
        quote! { Sync }
    };

    let ignored_expr = match &args.ignored {
        IgnoreSpec::No => quote! { ::gd_heckler::__private::IgnoreSpec::No },
        IgnoreSpec::Yes => quote! { ::gd_heckler::__private::IgnoreSpec::Yes },
        IgnoreSpec::YesWithReason(reason) => {
            quote! { ::gd_heckler::__private::IgnoreSpec::YesWithReason(#reason) }
        }
    };

    let should_panic_expr = match &args.should_panic {
        ShouldPanic::No => quote! { ::gd_heckler::__private::ShouldPanic::No },
        ShouldPanic::Yes => quote! { ::gd_heckler::__private::ShouldPanic::Yes },
        ShouldPanic::YesWithMessage(msg) => {
            quote! { ::gd_heckler::__private::ShouldPanic::YesWithMessage(#msg) }
        }
    };

    let scene_expr = match &args.scene {
        None => quote! { ::std::option::Option::None },
        Some(scene) => quote! { ::std::option::Option::Some(#scene) },
    };

    let timeout_expr = match args.timeout_secs {
        None => quote! { ::std::option::Option::None },
        Some(secs) => quote! { ::std::option::Option::Some(#secs) },
    };

    let focused = args.focused;
    let allow_orphans = args.allow_orphans;
    let tags = &args.tags;
    let line_expr = quote_spanned! { fn_ident.span() => ::std::line!() };

    Ok(quote! {
        #item_fn

        #(#cfg_attrs)*
        const _: () = {
            #wrapper

            ::gd_heckler::__private::inventory::submit! {
                ::gd_heckler::__private::TestCase {
                    name: #name_str,
                    module_path: ::std::module_path!(),
                    file: ::std::file!(),
                    line: #line_expr,
                    ignored: #ignored_expr,
                    focused: #focused,
                    should_panic: #should_panic_expr,
                    scene: #scene_expr,
                    tags: &[#(#tags),*],
                    timeout_secs: #timeout_expr,
                    allow_orphans: #allow_orphans,
                    func: ::gd_heckler::__private::TestFn::#variant(__gd_heckler_wrapper),
                }
            }
        };
    })
}

fn validate_signature(sig: &Signature) -> syn::Result<ParamMode> {
    if !sig.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            &sig.generics.params,
            "#[gdtest] functions cannot have generic parameters",
        ));
    }

    if let Some(where_clause) = &sig.generics.where_clause {
        return Err(syn::Error::new_spanned(
            where_clause,
            "#[gdtest] functions cannot have a `where` clause",
        ));
    }

    if let Some(variadic) = &sig.variadic {
        return Err(syn::Error::new_spanned(
            variadic,
            "#[gdtest] functions cannot be variadic",
        ));
    }

    if let Some(FnArg::Receiver(receiver)) = sig.inputs.first() {
        return Err(syn::Error::new_spanned(
            receiver,
            "#[gdtest] functions cannot take a `self` receiver",
        ));
    }

    if sig.inputs.len() > 1 {
        return Err(syn::Error::new_spanned(
            &sig.inputs,
            "#[gdtest] functions accept at most 1 parameter (`TestContext`, `&TestContext`, or `&mut TestContext`)",
        ));
    }

    match sig.inputs.first() {
        None => Ok(ParamMode::None),
        Some(FnArg::Receiver(_)) => unreachable!("checked above"),
        Some(FnArg::Typed(pat_type)) => match unwrap_type(&pat_type.ty) {
            Type::Reference(type_ref) => {
                if type_ref.mutability.is_some() {
                    Ok(ParamMode::MutRef)
                } else {
                    Ok(ParamMode::Ref)
                }
            }
            _ => Ok(ParamMode::Owned),
        },
    }
}

fn unwrap_type(mut ty: &Type) -> &Type {
    loop {
        match ty {
            Type::Group(group) => ty = &group.elem,
            Type::Paren(paren) => ty = &paren.elem,
            _ => return ty,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quote::quote;

    fn expand_str(attr: TokenStream, item: TokenStream) -> String {
        let out = expand_gdtest(attr, item).expect("expansion should succeed");
        // Parse as a syn::File to prove the emitted Rust syntax is completely valid!
        let parsed: syn::File =
            syn::parse2(out.clone()).expect("expanded output must be valid Rust syntax");
        assert!(
            parsed.items.len() == 2,
            "expected fn item + const registration item, got {}",
            parsed.items.len()
        );
        out.to_string()
    }

    fn assert_err_contains(attr: TokenStream, item: TokenStream, needle: &str) {
        let err = expand_gdtest(attr, item).expect_err("expansion should fail");
        let msg = err.to_string();
        assert!(
            msg.contains(needle),
            "expected error containing {needle:?}, got {msg:?}"
        );
    }

    #[test]
    fn sync_zero_params() {
        let out = expand_str(
            quote! {},
            quote! {
                fn basic_test() {
                    assert_eq!(1 + 1, 2);
                }
            },
        );
        assert!(out.contains("fn basic_test ()"));
        assert!(out.contains("let __res = basic_test () ;"));
        assert!(
            out.contains(":: gd_heckler :: __private :: TestFn :: Sync (__gd_heckler_wrapper)")
        );
        assert!(out.contains("name : \"basic_test\""));
        assert!(out.contains("ignored : :: gd_heckler :: __private :: IgnoreSpec :: No"));
        assert!(out.contains("focused : false"));
        assert!(out.contains("should_panic : :: gd_heckler :: __private :: ShouldPanic :: No"));
        assert!(out.contains("scene : :: std :: option :: Option :: None"));
        assert!(out.contains("tags : & []"));
        assert!(out.contains("timeout_secs : :: std :: option :: Option :: None"));
        assert!(out.contains("allow_orphans : false"));
    }

    #[test]
    fn sync_owned_ref_and_mut_ref_ctx() {
        let owned = expand_str(quote! {}, quote! { fn t1(ctx: TestContext) {} });
        assert!(owned.contains("let __res = t1 (__ctx) ;"));

        let owned_mut = expand_str(
            quote! {},
            quote! { fn t2(mut ctx: gd_heckler::TestContext) {} },
        );
        assert!(owned_mut.contains("let __res = t2 (__ctx) ;"));

        let shared_ref = expand_str(quote! {}, quote! { fn t3(ctx: &TestContext) {} });
        assert!(shared_ref.contains("let __res = t3 (& __ctx) ;"));

        let mut_ref = expand_str(quote! {}, quote! { fn t4(ctx: &mut TestContext) {} });
        assert!(mut_ref.contains("let __res = t4 (& mut __ctx) ;"));
    }

    #[test]
    fn async_signatures_and_return_result() {
        let out = expand_str(
            quote! {},
            quote! {
                async fn async_test(ctx: &mut TestContext) -> Result<(), String> {
                    Ok(())
                }
            },
        );
        let expected_ret = quote! {
            ::std::pin::Pin<::std::boxed::Box<dyn ::std::future::Future<Output = ::std::result::Result<(), ::std::string::String>> + 'static>>
        }
        .to_string();
        assert!(out.contains(&expected_ret), "output was:\n{out}");
        assert!(out.contains(":: std :: boxed :: Box :: pin (async move { let __res = async_test (& mut __ctx) . await ; :: gd_heckler :: __private :: IntoTestResult :: into_test_result (__res) })"));
        assert!(
            out.contains(":: gd_heckler :: __private :: TestFn :: Async (__gd_heckler_wrapper)")
        );
    }

    #[test]
    fn all_gdtest_arguments() {
        let out = expand_str(
            quote! {
                focus,
                should_panic = "boom",
                scene = "res://scenes/main.tscn",
                tag = "physics",
                tags = ["integration", "slow",],
                tag = "extra",
                timeout = 5.5,
                allow_orphans,
            },
            quote! { fn full_test() {} },
        );
        assert!(out.contains("focused : true"));
        assert!(out.contains(
            "should_panic : :: gd_heckler :: __private :: ShouldPanic :: YesWithMessage (\"boom\")"
        ));
        assert!(
            out.contains("scene : :: std :: option :: Option :: Some (\"res://scenes/main.tscn\")")
        );
        assert!(out.contains("tags : & [\"physics\" , \"integration\" , \"slow\" , \"extra\"]"));
        assert!(out.contains("timeout_secs : :: std :: option :: Option :: Some (5.5f64)"));
        assert!(out.contains("allow_orphans : true"));
    }

    #[test]
    fn scene_uid_and_int_timeout() {
        let out = expand_str(
            quote! {
                scene = "uid://c2ab34def",
                timeout = 10,
                skip = "not ready",
                should_panic,
            },
            quote! { fn uid_test() {} },
        );
        assert!(out.contains("scene : :: std :: option :: Option :: Some (\"uid://c2ab34def\")"));
        assert!(
            out.contains("timeout_secs : :: std :: option :: Option :: Some (10f64)")
                || out.contains("timeout_secs : :: std :: option :: Option :: Some (10.0f64)")
        );
        assert!(out.contains(
            "ignored : :: gd_heckler :: __private :: IgnoreSpec :: YesWithReason (\"not ready\")"
        ));
        assert!(out.contains("should_panic : :: gd_heckler :: __private :: ShouldPanic :: Yes"));
    }

    #[test]
    fn skip_and_ignore_flags() {
        let out_skip = expand_str(quote! { skip }, quote! { fn a() {} });
        assert!(out_skip.contains("ignored : :: gd_heckler :: __private :: IgnoreSpec :: Yes"));

        let out_ignore = expand_str(quote! { ignore }, quote! { fn b() {} });
        assert!(out_ignore.contains("ignored : :: gd_heckler :: __private :: IgnoreSpec :: Yes"));

        let out_ignore_reason = expand_str(quote! { ignore = "flaky" }, quote! { fn c() {} });
        assert!(out_ignore_reason.contains(
            "ignored : :: gd_heckler :: __private :: IgnoreSpec :: YesWithReason (\"flaky\")"
        ));
    }

    #[test]
    fn std_rust_test_attrs_are_parsed_and_stripped() {
        let out = expand_str(
            quote! {},
            quote! {
                /// Doc comment preserved
                #[allow(clippy::all)]
                #[ignore = "waiting on upstream"]
                #[should_panic(expected = "index out of bounds")]
                fn std_attrs_test() {}
            },
        );
        // Original fn should keep doc comment and #[allow(...)]
        assert!(out.contains("Doc comment preserved"));
        assert!(out.contains("# [allow (clippy :: all)]"));
        // #[ignore] and #[should_panic] must be stripped from emitted fn
        assert!(!out.contains("# [ignore"));
        assert!(!out.contains("# [should_panic"));
        // Values should be reflected in TestCase
        assert!(out.contains("ignored : :: gd_heckler :: __private :: IgnoreSpec :: YesWithReason (\"waiting on upstream\")"));
        assert!(out.contains("should_panic : :: gd_heckler :: __private :: ShouldPanic :: YesWithMessage (\"index out of bounds\")"));
    }

    #[test]
    fn std_bare_ignore_and_should_panic() {
        let out = expand_str(
            quote! {},
            quote! {
                #[ignore]
                #[should_panic]
                fn bare_attrs() {}
            },
        );
        assert!(!out.contains("# [ignore"));
        assert!(!out.contains("# [should_panic"));
        assert!(out.contains("ignored : :: gd_heckler :: __private :: IgnoreSpec :: Yes"));
        assert!(out.contains("should_panic : :: gd_heckler :: __private :: ShouldPanic :: Yes"));
    }

    #[test]
    fn cfg_attrs_preserved_on_fn_and_const_block() {
        let tokens = expand_gdtest(
            quote! {},
            quote! {
                #[cfg(feature = "extra")]
                #[cfg(not(target_os = "macos"))]
                fn gated_test() {}
            },
        )
        .expect("expansion should succeed");

        let file: syn::File = syn::parse2(tokens).expect("valid rust");
        let syn::Item::Fn(ref f) = file.items[0] else {
            panic!("first item should be fn");
        };
        let syn::Item::Const(ref c) = file.items[1] else {
            panic!("second item should be const");
        };
        assert_eq!(f.attrs.len(), 2);
        assert_eq!(c.attrs.len(), 2);
        assert!(c.attrs.iter().all(|a| a.path().is_ident("cfg")));
    }

    #[test]
    fn rejects_invalid_signatures() {
        assert_err_contains(quote! {}, quote! { fn m(&self) {} }, "self");
        assert_err_contains(
            quote! {},
            quote! { fn m(self, ctx: TestContext) {} },
            "self",
        );
        assert_err_contains(
            quote! {},
            quote! { fn two(a: TestContext, b: i32) {} },
            "at most 1 parameter",
        );
        assert_err_contains(quote! {}, quote! { fn gen<T>() {} }, "generic");
        assert_err_contains(quote! {}, quote! { fn wh() where i32: Copy {} }, "where");
    }

    #[test]
    fn rejects_invalid_args_and_conflicts() {
        assert_err_contains(
            quote! { focus, skip },
            quote! { fn f() {} },
            "cannot be combined",
        );
        assert_err_contains(
            quote! { focus, ignore = "nope" },
            quote! { fn f() {} },
            "cannot be combined",
        );
        assert_err_contains(
            quote! { focus },
            quote! { #[ignore] fn f() {} },
            "cannot be combined",
        );
        assert_err_contains(
            quote! { unknown_key },
            quote! { fn f() {} },
            "unknown `#[gdtest]` argument",
        );
        assert_err_contains(
            quote! { scene = "scenes/main.tscn" },
            quote! { fn f() {} },
            "res://",
        );
        assert_err_contains(quote! { timeout = 0 }, quote! { fn f() {} }, "positive");
        assert_err_contains(quote! { timeout = 0.0 }, quote! { fn f() {} }, "positive");
        assert_err_contains(quote! { timeout = -5 }, quote! { fn f() {} }, "positive");
        assert_err_contains(quote! { timeout = -1.5 }, quote! { fn f() {} }, "positive");
        assert_err_contains(quote! { timeout = "5" }, quote! { fn f() {} }, "positive");
        assert_err_contains(
            quote! { focus, focus },
            quote! { fn f() {} },
            "duplicate `focus`",
        );
        assert_err_contains(
            quote! { skip, ignore },
            quote! { fn f() {} },
            "duplicate `ignore`/`skip`",
        );
        assert_err_contains(
            quote! { ignore },
            quote! { #[ignore] fn f() {} },
            "duplicate `ignore`/`skip`",
        );
        assert_err_contains(
            quote! { should_panic },
            quote! { #[should_panic] fn f() {} },
            "duplicate `should_panic`",
        );
        assert_err_contains(
            quote! { scene = "res://a.tscn", scene = "res://b.tscn" },
            quote! { fn f() {} },
            "duplicate `scene`",
        );
        assert_err_contains(
            quote! { timeout = 1, timeout = 2 },
            quote! { fn f() {} },
            "duplicate `timeout`",
        );
        assert_err_contains(
            quote! { focus = true },
            quote! { fn f() {} },
            "does not take a value",
        );
        assert_err_contains(
            quote! { allow_orphans, allow_orphans },
            quote! { fn f() {} },
            "duplicate `allow_orphans`",
        );
        assert_err_contains(
            quote! { allow_orphans = true },
            quote! { fn f() {} },
            "does not take a value",
        );
        assert_err_contains(
            quote! {},
            quote! { #[should_panic(foo = "bar")] fn f() {} },
            "expected `#[should_panic",
        );
        assert_err_contains(
            quote! {},
            quote! { #[ignore(foo)] fn f() {} },
            "expected `#[ignore]",
        );
    }

    #[test]
    fn rejects_non_function_item() {
        assert_err_contains(quote! {}, quote! { struct NotAFn; }, "expected `fn`");
    }

    #[test]
    fn raw_ident_and_visibility_and_async_variants() {
        let out_raw = expand_str(quote! {}, quote! { pub fn r#type() {} });
        assert!(out_raw.contains("pub fn r#type ()"));
        assert!(out_raw.contains("let __res = r#type () ;"));
        assert!(out_raw.contains("name : \"type\""));

        let out_async_zero = expand_str(quote! {}, quote! { pub(crate) async fn a0() {} });
        assert!(out_async_zero.contains("pub (crate) async fn a0 ()"));
        assert!(out_async_zero.contains("let __res = a0 () . await ;"));

        let out_async_owned = expand_str(quote! {}, quote! { async fn a1(ctx: TestContext) {} });
        assert!(out_async_owned.contains("let __res = a1 (__ctx) . await ;"));

        let out_async_ref = expand_str(quote! {}, quote! { async fn a2(ctx: (&TestContext)) {} });
        assert!(out_async_ref.contains("let __res = a2 (& __ctx) . await ;"));
    }

    #[test]
    fn only_cfg_attrs_copied_to_const_block() {
        let tokens = expand_gdtest(
            quote! {},
            quote! {
                /// Some doc
                #[allow(dead_code)]
                #[cfg(test)]
                fn gated() {}
            },
        )
        .unwrap();
        let file: syn::File = syn::parse2(tokens).unwrap();
        let syn::Item::Fn(ref f) = file.items[0] else {
            panic!("expected fn");
        };
        let syn::Item::Const(ref c) = file.items[1] else {
            panic!("expected const");
        };
        assert_eq!(f.attrs.len(), 3);
        assert_eq!(c.attrs.len(), 1);
        assert!(c.attrs[0].path().is_ident("cfg"));
    }
}
