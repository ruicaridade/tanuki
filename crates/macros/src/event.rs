use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Fields, Ident, ItemStruct, LitBool, LitStr, Path, Token, parenthesized};

use crate::syntax::path_name;

pub struct Arguments {
    name: LitStr,
    facets: Vec<Path>,
    trigger_fields: Vec<Ident>,
    upgrade: Option<Path>,
    flags: Vec<(Ident, bool)>,
}

const FLAGS: [&str; 5] = [
    "activity",
    "background",
    "store_unmatched",
    "counts_as_hop",
    "starts_workflows",
];

impl Parse for Arguments {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut found = Self {
            name: input.parse()?,
            facets: Vec::new(),
            trigger_fields: Vec::new(),
            upgrade: None,
            flags: Vec::new(),
        };

        while input.parse::<Option<Token![,]>>()?.is_some() && !input.is_empty() {
            let key: Ident = input.parse()?;

            if key == "is" {
                let content;
                parenthesized!(content in input);
                found
                    .facets
                    .extend(Punctuated::<Path, Token![,]>::parse_terminated(&content)?);
            } else if key == "trigger_fields" {
                let content;
                parenthesized!(content in input);
                found
                    .trigger_fields
                    .extend(Punctuated::<Ident, Token![,]>::parse_terminated(&content)?);
            } else if key == "upgrade" {
                input.parse::<Token![=]>()?;
                found.upgrade = Some(input.parse()?);
            } else if FLAGS.iter().any(|flag| key == flag) {
                let value = match input.parse::<Option<Token![=]>>()? {
                    Some(_) => input.parse::<LitBool>()?.value,
                    None => true,
                };
                found.flags.push((key, value));
            } else {
                return Err(syn::Error::new(key.span(), "unknown event option"));
            }
        }

        Ok(found)
    }
}

pub fn expand(arguments: Arguments, item: ItemStruct) -> syn::Result<TokenStream> {
    let Arguments {
        name,
        facets,
        trigger_fields,
        upgrade,
        flags,
    } = arguments;
    let ident = &item.ident;

    let flag = |wanted: &str, default: bool| {
        flags
            .iter()
            .find(|(key, _)| key == wanted)
            .map_or(default, |(_, value)| *value)
    };
    let conversational = facets.iter().any(|facet| path_name(facet) == "Conversational");
    let activity = flag("activity", false);
    let background = flag("background", false);
    let store_unmatched = flag("store_unmatched", true);
    let counts_as_hop = flag("counts_as_hop", true);
    let starts_workflows = flag("starts_workflows", !conversational);

    let derived = facets.iter().filter_map(|facet| derive_facet(facet, &item));
    let upgrade = upgrade.map_or_else(|| quote!(None), |path| quote!(Some(#path)));
    let trigger_fields = trigger_fields.iter().map(Ident::to_string);

    Ok(quote! {
        #[derive(
            Clone,
            Debug,
            ::tanuki::serde::Serialize,
            ::tanuki::serde::Deserialize,
            ::tanuki::schemars::JsonSchema,
        )]
        #[serde(crate = "::tanuki::serde")]
        #[schemars(crate = "::tanuki::schemars")]
        #item

        #(#derived)*

        const _: () = {
            static KIND: ::tanuki::event::Kind = ::tanuki::event::Kind {
                name: #name,
                package: env!("CARGO_PKG_NAME"),
                type_id: || ::std::any::TypeId::of::<#ident>(),
                trigger_fields: &[#(#trigger_fields),*],
                activity: #activity,
                background: #background,
                store_unmatched: #store_unmatched,
                counts_as_hop: #counts_as_hop,
                starts_workflows: #starts_workflows,
                upgrade: #upgrade,
                parse: ::tanuki::event::parse_body::<#ident>,
                dump: ::tanuki::event::dump_body::<#ident>,
                schema: ::tanuki::event::schema_of::<#ident>,
                facets: &[
                    ::tanuki::event::Facet {
                        id: || ::std::any::TypeId::of::<#ident>(),
                        view: |body| {
                            let event = ::tanuki::event::downcast::<#ident>(body);
                            ::std::sync::Arc::new(event)
                        },
                    },
                    #(::tanuki::event::Facet {
                        id: || ::std::any::TypeId::of::<dyn #facets>(),
                        view: |body| {
                            let event: ::std::sync::Arc<dyn #facets> =
                                ::tanuki::event::downcast::<#ident>(body);
                            ::std::sync::Arc::new(event)
                        },
                    },)*
                ],
            };

            impl ::tanuki::event::Event for #ident {
                const NAME: &'static str = #name;

                fn kind() -> &'static ::tanuki::event::Kind {
                    &KIND
                }
            }

            ::tanuki::inventory::submit! { ::tanuki::event::Registered(&KIND) }
        };
    })
}

fn derive_facet(facet: &Path, item: &ItemStruct) -> Option<TokenStream> {
    let (method, field, kind) = match path_name(facet).as_str() {
        "BotEvent" => (quote!(bot_id), "bot_id", quote!(::tanuki::uuid::Uuid)),
        "PersonalEvent" => (quote!(user_id), "user_id", quote!(::tanuki::uuid::Uuid)),
        "WriteRequested" => (
            quote!(binding),
            "binding",
            quote!(&::tanuki::schema::connection::BotConnectionVersion),
        ),
        _ => return None,
    };

    let Fields::Named(fields) = &item.fields else {
        return None;
    };

    if !fields
        .named
        .iter()
        .any(|named| named.ident.as_ref().is_some_and(|name| name == field))
    {
        return None;
    }

    let ident = &item.ident;
    let value = if field == "binding" {
        quote!(&self.binding)
    } else {
        quote!(self.#method)
    };

    Some(quote! {
        impl #facet for #ident {
            fn #method(&self) -> #kind {
                #value
            }
        }
    })
}
