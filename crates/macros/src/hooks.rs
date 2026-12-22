use proc_macro2::TokenStream;
use quote::quote;
use syn::{Attribute, Expr, ImplItem, ItemImpl, LitStr, Path};

use crate::syntax::{parameters, wrapped};

#[derive(Default)]
struct Options {
    name: Option<LitStr>,
    when: Option<Expr>,
    accepts: Option<Path>,
    partition: Option<Expr>,
    priority: Option<Expr>,
    external_write: bool,
    checkpointed: bool,
    silent_failure: bool,
}

impl Options {
    fn read(attribute: &Attribute) -> syn::Result<Self> {
        let mut found = Self::default();

        attribute.parse_nested_meta(|meta| {
            if meta.path.is_ident("name") {
                found.name = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("when") {
                found.when = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("accepts") {
                found.accepts = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("partition") {
                found.partition = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("priority") {
                found.priority = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("external_write") {
                found.external_write = true;
            } else if meta.path.is_ident("checkpointed") {
                found.checkpointed = true;
            } else if meta.path.is_ident("silent_failure") {
                found.silent_failure = true;
            } else {
                return Err(meta.error("unknown hook option"));
            }

            Ok(())
        })?;

        Ok(found)
    }
}

pub fn expand(mut item: ItemImpl) -> syn::Result<TokenStream> {
    let owner = item.self_ty.clone();
    let mut declared = Vec::new();

    for entry in &mut item.items {
        let ImplItem::Fn(method) = entry else { continue };
        let Some(position) = method
            .attrs
            .iter()
            .position(|attribute| attribute.path().is_ident("hook"))
        else {
            continue;
        };

        let options = Options::read(&method.attrs.remove(position))?;
        let ident = &method.sig.ident;
        let types = parameters(method.sig.inputs.iter());
        let event = types.first().and_then(wrapped).ok_or_else(|| {
            syn::Error::new_spanned(
                &method.sig,
                "a hook takes On<Event> first, then what it depends on",
            )
        })?;
        let dependencies = &types[1..];
        let name = options
            .name
            .map_or_else(|| ident.to_string(), |name| name.value());

        let when = options.when.map(|test| quote!(.when(#test)));
        let accepts = options
            .accepts
            .map(|test| quote!(.when({ let owner = owner.clone(); move |event| #test(&*owner, event) })));
        let partition = options.partition.map(|key| quote!(.partition(#key)));
        let priority = options.priority.map(|rank| quote!(.priority(#rank)));
        let external_write = options.external_write.then(|| quote!(.external_write()));
        let checkpointed = options.checkpointed.then(|| quote!(.checkpointed()));
        let silent_failure = options.silent_failure.then(|| quote!(.silent_failure()));

        declared.push(quote! {
            ::tanuki::hooks::Hook::on::<#event>(::tanuki::hooks::Owner::name(&*owner), #name)
                #when #accepts #partition #priority #external_write #checkpointed #silent_failure
                .needs(<(#(#dependencies,)*) as ::tanuki::scope::FromScope>::needs())
                .run({
                    let owner = owner.clone();
                    move |event, scope| {
                        let owner = owner.clone();
                        async move {
                            owner.#ident(
                                event,
                                #(<#dependencies as ::tanuki::scope::FromScope>::from_scope(&scope).await?),*
                            ).await
                        }
                    }
                })
        });
    }

    Ok(quote! {
        #item

        ::tanuki::inventory::submit! {
            ::tanuki::hooks::DeclaredBy {
                owner: || ::std::any::TypeId::of::<#owner>(),
                hooks: |owner| {
                    let owner: ::std::sync::Arc<#owner> =
                        owner.downcast().expect("hooks are declared by their owner");
                    vec![#(#declared),*]
                },
            }
        }
    })
}
