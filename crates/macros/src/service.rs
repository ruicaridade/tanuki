use proc_macro2::TokenStream;
use quote::quote;
use syn::punctuated::Punctuated;
use syn::{Data, DeriveInput, Fields, ItemFn, ReturnType, Token, Type};

use crate::syntax::{find_wrapped, parameters};

pub fn expand_provider(item: ItemFn) -> syn::Result<TokenStream> {
    let ident = &item.sig.ident;
    let ReturnType::Type(_, returned) = &item.sig.output else {
        return Err(syn::Error::new_spanned(
            &item.sig,
            "a provider returns Result<Arc<T>>",
        ));
    };
    let output = find_wrapped(returned, "Arc")
        .ok_or_else(|| syn::Error::new_spanned(returned, "a provider returns Result<Arc<T>>"))?;
    let dependencies = parameters(item.sig.inputs.iter());
    let wait = item.sig.asyncness.map(|_| quote!(.await));

    Ok(quote! {
        #item

        ::tanuki::inventory::submit! {
            ::tanuki::scope::Provider {
                output: ::tanuki::scope::Key::of::<#output>,
                needs: <(#(#dependencies,)*) as ::tanuki::scope::FromScope>::needs,
                build: |scope| ::std::boxed::Box::pin(async move {
                    let built: ::std::sync::Arc<#output> = #ident(
                        #(<#dependencies as ::tanuki::scope::FromScope>::from_scope(&scope).await?),*
                    )#wait?;
                    Ok(::std::sync::Arc::new(built) as ::tanuki::scope::Stored)
                }),
            }
        }
    })
}

pub fn expand_service(item: DeriveInput) -> syn::Result<TokenStream> {
    let ident = &item.ident;
    let mut capabilities: Vec<Type> = Vec::new();

    for attribute in item
        .attrs
        .iter()
        .filter(|attribute| attribute.path().is_ident("service"))
    {
        capabilities.extend(attribute.parse_args_with(Punctuated::<Type, Token![,]>::parse_terminated)?);
    }

    let Data::Struct(data) = &item.data else {
        return Err(syn::Error::new_spanned(ident, "a service is a struct"));
    };
    let (names, types): (Vec<_>, Vec<_>) = match &data.fields {
        Fields::Named(fields) => fields
            .named
            .iter()
            .map(|field| (field.ident.clone(), field.ty.clone()))
            .unzip(),
        Fields::Unit => (Vec::new(), Vec::new()),
        Fields::Unnamed(fields) => {
            return Err(syn::Error::new_spanned(
                fields,
                "a service names its dependencies",
            ));
        }
    };

    Ok(quote! {
        ::tanuki::inventory::submit! {
            ::tanuki::scope::Provider {
                output: ::tanuki::scope::Key::of::<#ident>,
                needs: <(#(#types,)*) as ::tanuki::scope::FromScope>::needs,
                build: |scope| ::std::boxed::Box::pin(async move {
                    let built = ::std::sync::Arc::new(#ident {
                        #(#names: <#types as ::tanuki::scope::FromScope>::from_scope(&scope).await?),*
                    });
                    Ok(::std::sync::Arc::new(built) as ::tanuki::scope::Stored)
                }),
            }
        }

        #(::tanuki::inventory::submit! {
            ::tanuki::scope::Provider {
                output: ::tanuki::scope::Key::of::<#capabilities>,
                needs: || vec![::tanuki::scope::Key::of::<#ident>()],
                build: |scope| ::std::boxed::Box::pin(async move {
                    let built: ::std::sync::Arc<#capabilities> = scope.get::<#ident>().await?.into_inner();
                    Ok(::std::sync::Arc::new(built) as ::tanuki::scope::Stored)
                }),
            }
        })*
    })
}
