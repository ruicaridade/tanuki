use proc_macro2::TokenStream;
use quote::quote;
use syn::{Attribute, Item, ItemEnum};

pub fn expand(item: Item) -> syn::Result<TokenStream> {
    match item {
        Item::Struct(item) => {
            let strict = if flattens(&item.fields) {
                None
            } else {
                Some(quote!(deny_unknown_fields,))
            };

            Ok(quote! {
                #[derive(
                    Clone,
                    Debug,
                    PartialEq,
                    ::tanuki::serde::Serialize,
                    ::tanuki::serde::Deserialize,
                    ::tanuki::schemars::JsonSchema,
                    ::tanuki::utoipa::ToSchema,
                    ::tanuki::garde::Validate,
                )]
                #[serde(#strict crate = "::tanuki::serde")]
                #[schemars(crate = "::tanuki::schemars")]
                #[garde(allow_unvalidated)]
                #item
            })
        }
        Item::Enum(item) if is_plain(&item) => {
            let rename = (!sets_serde(&item.attrs)).then(|| quote!(rename_all = "snake_case",));

            Ok(quote! {
                #[derive(
                    Clone,
                    Copy,
                    Debug,
                    PartialEq,
                    Eq,
                    PartialOrd,
                    Ord,
                    Hash,
                    ::tanuki::serde::Serialize,
                    ::tanuki::serde::Deserialize,
                    ::tanuki::schemars::JsonSchema,
                    ::tanuki::utoipa::ToSchema,
                    ::tanuki::strum::Display,
                    ::tanuki::strum::EnumString,
                    ::tanuki::strum::EnumIter,
                    ::tanuki::strum::IntoStaticStr,
                )]
                #[serde(#rename crate = "::tanuki::serde")]
                #[strum(serialize_all = "snake_case", crate = "::tanuki::strum")]
                #[schemars(crate = "::tanuki::schemars")]
                #item
            })
        }
        Item::Enum(item) => Ok(quote! {
            #[derive(
                Clone,
                Debug,
                PartialEq,
                ::tanuki::serde::Serialize,
                ::tanuki::serde::Deserialize,
                ::tanuki::schemars::JsonSchema,
                ::tanuki::utoipa::ToSchema,
                ::tanuki::garde::Validate,
            )]
            #[serde(crate = "::tanuki::serde")]
            #[schemars(crate = "::tanuki::schemars")]
            #[garde(allow_unvalidated)]
            #item
        }),
        other => Err(syn::Error::new_spanned(other, "a schema is a struct or an enum")),
    }
}

fn is_plain(item: &ItemEnum) -> bool {
    item.variants.iter().all(|variant| variant.fields.is_empty())
}

fn sets_serde(attributes: &[Attribute]) -> bool {
    attributes
        .iter()
        .any(|attribute| attribute.path().is_ident("serde"))
}

fn flattens(fields: &syn::Fields) -> bool {
    fields.iter().any(|field| {
        field.attrs.iter().any(|attribute| {
            let mut found = false;

            if attribute.path().is_ident("serde") {
                let _ = attribute.parse_nested_meta(|meta| {
                    found |= meta.path.is_ident("flatten");

                    if meta.input.peek(syn::Token![=]) {
                        meta.value()?.parse::<syn::Expr>()?;
                    }

                    Ok(())
                });
            }

            found
        })
    })
}
