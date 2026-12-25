use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::{Expr, Ident, ImplItem, ItemImpl, LitBool, LitStr, ReturnType, Token, Type, parse_quote};

use crate::syntax::{is_named, parameters, wrapped};

#[derive(Default)]
pub struct Arguments {
    plugin: Option<LitStr>,
    grant: Option<Ident>,
    external_write: Option<bool>,
    read_only: bool,
}

impl Parse for Arguments {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut found = Self::default();

        if input.peek(LitStr) {
            found.plugin = Some(input.parse()?);
            input.parse::<Option<Token![,]>>()?;
        }

        while !input.is_empty() {
            let key: Ident = input.parse()?;

            if key == "read_only" {
                found.read_only = true;
                input.parse::<Option<Token![,]>>()?;
                continue;
            }

            input.parse::<Token![=]>()?;

            if key == "grant" {
                found.grant = Some(input.parse()?);
            } else if key == "external_write" {
                found.external_write = Some(input.parse::<LitBool>()?.value);
            } else {
                return Err(syn::Error::new(key.span(), "expected grant, external_write or read_only"));
            }

            input.parse::<Option<Token![,]>>()?;
        }

        Ok(found)
    }
}

struct Declaration {
    description: Expr,
    scope: Option<Ident>,
    level: Option<Ident>,
    external_write: Option<bool>,
    read_only: bool,
    confirm: bool,
    requires_workspace: bool,
    previous_name: Option<LitStr>,
    checks: Option<Ident>,
    input: Option<Type>,
    resolves: Option<Ident>,
}

impl Parse for Declaration {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut found = Self {
            description: input.parse()?,
            scope: None,
            level: None,
            external_write: None,
            read_only: false,
            confirm: false,
            requires_workspace: false,
            previous_name: None,
            checks: None,
            input: None,
            resolves: None,
        };

        while input.parse::<Option<Token![,]>>()?.is_some() && !input.is_empty() {
            let key: Ident = input.parse()?;

            if key == "requires_workspace" {
                found.requires_workspace = true;
                continue;
            }

            if key == "read_only" {
                found.read_only = true;
                continue;
            }

            if key == "confirm" {
                found.confirm = true;
                continue;
            }

            input.parse::<Token![=]>()?;

            if key == "scope" {
                found.scope = Some(input.parse()?);
            } else if key == "level" {
                found.level = Some(input.parse()?);
            } else if key == "external_write" {
                found.external_write = Some(input.parse::<LitBool>()?.value);
            } else if key == "previous_name" {
                found.previous_name = Some(input.parse()?);
            } else if key == "checks" {
                found.checks = Some(input.parse()?);
            } else if key == "input" {
                found.input = Some(input.parse()?);
            } else if key == "resolves" {
                found.resolves = Some(input.parse()?);
            } else {
                return Err(syn::Error::new(
                    key.span(),
                    "expected scope, level, external_write, read_only, confirm, requires_workspace, \
                    previous_name, checks, input or resolves",
                ));
            }
        }

        if let (Some(kind), None) = (&found.input, &found.resolves) {
            return Err(syn::Error::new_spanned(kind, "input describes what a resolves method takes"));
        }

        Ok(found)
    }
}

pub fn expand(arguments: Arguments, mut item: ItemImpl) -> syn::Result<TokenStream> {
    let toolset = item.self_ty.clone();
    let plugin = arguments.plugin.map_or_else(|| quote!(::tanuki::tool::CORE), |name| quote!(#name));
    let grant =
        arguments.grant.map_or_else(|| quote!(None), |grant| quote!(Some(::tanuki::tool::ToolGrant::#grant)));
    let mut specs = Vec::new();
    let mut calls = Vec::new();
    let mut checks = Vec::new();
    let mut resolutions = Vec::new();

    for entry in &mut item.items {
        let ImplItem::Fn(method) = entry else { continue };
        let Some(position) = method.attrs.iter().position(|attribute| attribute.path().is_ident("tool"))
        else {
            continue;
        };

        let declared: Declaration = method.attrs.remove(position).parse_args()?;
        let ident = &method.sig.ident;
        let name = ident.to_string();
        let types = parameters(method.sig.inputs.iter());
        let inputs: Vec<&Type> = types.iter().filter(|kind| !is_named(kind, "ToolContext")).collect();

        if inputs.len() > 1 {
            return Err(syn::Error::new_spanned(
                &method.sig,
                "a tool takes at most one schema besides &ToolContext",
            ));
        }

        let ReturnType::Type(_, returned) = &method.sig.output else {
            return Err(syn::Error::new_spanned(&method.sig, "a tool returns a Result with its schema"));
        };
        let output = wrapped(returned).unwrap_or_else(|| parse_quote!(()));
        let input = inputs.first().map_or_else(|| quote!(::tanuki::tool::NoInput), |kind| quote!(#kind));
        let offered = declared.input.map_or_else(|| input.clone(), |kind| quote!(#kind));
        let description = declared.description;
        let scope = declared.scope.unwrap_or_else(|| Ident::new("Always", ident.span()));
        let level = declared.level.unwrap_or_else(|| Ident::new("Use", ident.span()));
        let read_only = declared.read_only || (arguments.read_only && declared.external_write.is_none());
        let external_write =
            !read_only && declared.external_write.or(arguments.external_write).unwrap_or(true);
        let confirm = declared.confirm;
        let requires_workspace = declared.requires_workspace;
        let previous_name = declared.previous_name.map_or_else(|| quote!(None), |name| quote!(Some(#name)));
        let values = types
            .iter()
            .map(|kind| if is_named(kind, "ToolContext") { quote!(context) } else { quote!(input) });

        specs.push(quote! {
            ::tanuki::tool::ToolSpec {
                name: #name,
                previous_name: #previous_name,
                description: (#description).into(),
                scope: ::tanuki::tool::ToolScope::#scope,
                level: ::tanuki::schema::access::BotAccessLevel::#level,
                external_write: #external_write,
                read_only: #read_only,
                confirm: #confirm,
                requires_workspace: #requires_workspace,
                input_schema: ::tanuki::schema::json_schema::<#offered>(),
                output_schema: <#output as ::tanuki::tool::IntoOutput>::schema,
            }
        });

        if let Some(check) = declared.checks {
            checks.push(quote! {
                #name => self.#check(context, ::tanuki::schema::parse(arguments)?).await,
            });
        }

        if let Some(resolve) = declared.resolves {
            resolutions.push(quote! {
                #name => self.#resolve(context, ::tanuki::schema::parse(arguments)?).await.map(Some),
            });
        }

        calls.push(quote! {
            #name => {
                #[allow(unused_variables)]
                let input: #input = ::tanuki::schema::parse(arguments)?;
                ::tanuki::tool::IntoOutput::into_output(self.#ident(#(#values),*).await?)
            }
        });
    }

    let further_checks = (!checks.is_empty()).then(|| {
        quote! {
            async fn further_checks(
                &self,
                context: &::tanuki::tool::ToolContext,
                name: &str,
                arguments: ::tanuki::serde_json::Value,
            ) -> ::tanuki::Result<Vec<::tanuki::tool::FurtherCheck>> {
                match name {
                    #(#checks)*
                    _ => Ok(Vec::new()),
                }
            }
        }
    });

    let resolve = (!resolutions.is_empty()).then(|| {
        quote! {
            async fn resolve(
                &self,
                context: &::tanuki::tool::ToolContext,
                name: &str,
                arguments: ::tanuki::serde_json::Value,
            ) -> ::tanuki::Result<Option<::tanuki::tool::ResolvedCall>> {
                match name {
                    #(#resolutions)*
                    _ => Ok(None),
                }
            }
        }
    });

    Ok(quote! {
        #item

        impl ::tanuki::tool::DeclaredTools for #toolset {
            fn declared() -> &'static [::tanuki::tool::ToolSpec] {
                static SPECS: ::std::sync::LazyLock<Vec<::tanuki::tool::ToolSpec>> =
                    ::std::sync::LazyLock::new(|| vec![#(#specs),*]);
                &SPECS
            }
        }

        #[::tanuki::async_trait]
        impl ::tanuki::tool::Toolset for #toolset {
            fn plugin(&self) -> &'static str {
                #plugin
            }

            fn grant(&self) -> Option<::tanuki::tool::ToolGrant> {
                #grant
            }

            fn specs(&self) -> &'static [::tanuki::tool::ToolSpec] {
                <Self as ::tanuki::tool::DeclaredTools>::declared()
            }

            async fn call(
                &self,
                context: &::tanuki::tool::ToolContext,
                name: &str,
                arguments: ::tanuki::serde_json::Value,
            ) -> ::tanuki::Result<::tanuki::tool::ToolOutput> {
                match name {
                    #(#calls)*
                    _ => Err(::tanuki::tool::ToolError::Unknown { name: name.to_owned() }.into()),
                }
            }

            #further_checks

            #resolve
        }
    })
}
