use proc_macro2::TokenStream;
use quote::{ToTokens, quote};
use syn::{Attribute, Data, DeriveInput, Expr, Fields, Ident, LitStr};

#[derive(Clone, Default)]
struct Traits {
    name: Option<LitStr>,
    status: Option<TokenStream>,
    permanent: bool,
    unwritten: bool,
    transparent: bool,
}

impl Traits {
    fn read(mut self, attributes: &[Attribute]) -> syn::Result<Self> {
        for attribute in attributes.iter().filter(|attribute| attribute.path().is_ident("failure")) {
            attribute.parse_nested_meta(|meta| {
                if meta.path.is_ident("name") {
                    self.name = Some(meta.value()?.parse()?);
                } else if meta.path.is_ident("status") {
                    self.status = Some(status(&meta.value()?.parse()?)?);
                } else if meta.path.is_ident("permanent") {
                    self.permanent = true;
                } else if meta.path.is_ident("unwritten") {
                    self.unwritten = true;
                } else if meta.path.is_ident("transparent") {
                    self.transparent = true;
                } else {
                    return Err(meta.error("expected name, status, permanent, unwritten or transparent"));
                }

                Ok(())
            })?;
        }

        Ok(self)
    }

    fn name_for(&self, ident: &Ident) -> TokenStream {
        self.name.as_ref().map_or_else(|| ident.to_string().into_token_stream(), ToTokens::into_token_stream)
    }

    fn status_or_none(&self) -> TokenStream {
        self.status.as_ref().map_or_else(|| quote!(None), |status| quote!(Some(#status)))
    }
}

fn status(value: &Expr) -> syn::Result<TokenStream> {
    match value {
        Expr::Path(path) if path.path.get_ident().is_some() => Ok(quote!(::tanuki::http::StatusCode::#path)),
        other => Err(syn::Error::new_spanned(other, "expected a status such as NOT_FOUND")),
    }
}

pub fn expand(item: DeriveInput) -> syn::Result<TokenStream> {
    let ident = &item.ident;
    let shared = Traits::default().read(&item.attrs)?;

    let (names, statuses, permanents, unwrittens, sources, internals) = match &item.data {
        Data::Struct(_) => {
            let name = shared.name_for(ident);
            let status = shared.status_or_none();
            let (permanent, unwritten) = (shared.permanent, shared.unwritten);

            return Ok(quote! {
                impl ::tanuki::error::Failure for #ident {
                    fn name(&self) -> &'static str { #name }
                    fn status(&self) -> Option<::tanuki::http::StatusCode> { #status }
                    fn permanent(&self) -> bool { #permanent }
                    fn unwritten(&self) -> bool { #unwritten }
                }
            });
        }
        Data::Enum(data) => {
            let mut arms = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());

            for variant in &data.variants {
                let traits = shared.clone().read(&variant.attrs)?;
                let name = &variant.ident;

                if traits.transparent {
                    if !matches!(&variant.fields, Fields::Unnamed(fields) if fields.unnamed.len() == 1) {
                        return Err(syn::Error::new_spanned(
                            variant,
                            "a transparent failure wraps one error",
                        ));
                    }

                    arms.0.push(quote!(Self::#name(inner) => ::tanuki::error::Failure::name(inner)));
                    arms.1.push(quote!(Self::#name(inner) => ::tanuki::error::Failure::status(inner)));
                    arms.2.push(quote!(Self::#name(inner) => ::tanuki::error::Failure::permanent(inner)));
                    arms.3.push(quote!(Self::#name(inner) => ::tanuki::error::Failure::unwritten(inner)));
                    arms.4.push(quote!(Self::#name(inner) => ::tanuki::error::Failure::headers(inner)));
                    arms.5.push(quote!(Self::#name(inner) => ::tanuki::error::Failure::internal(inner)));
                    continue;
                }

                let label = traits.name_for(name);
                let status = traits.status_or_none();
                let (permanent, unwritten) = (traits.permanent, traits.unwritten);

                arms.0.push(quote!(Self::#name { .. } => #label));
                arms.1.push(quote!(Self::#name { .. } => #status));
                arms.2.push(quote!(Self::#name { .. } => #permanent));
                arms.3.push(quote!(Self::#name { .. } => #unwritten));
                arms.4.push(quote!(Self::#name { .. } => Vec::new()));
                arms.5.push(quote!(Self::#name { .. } => false));
            }

            arms
        }
        Data::Union(_) => return Err(syn::Error::new_spanned(ident, "a failure is a struct or an enum")),
    };

    Ok(quote! {
        impl ::tanuki::error::Failure for #ident {
            fn name(&self) -> &'static str { match self { #(#names,)* } }
            fn status(&self) -> Option<::tanuki::http::StatusCode> { match self { #(#statuses,)* } }
            fn permanent(&self) -> bool { match self { #(#permanents,)* } }
            fn unwritten(&self) -> bool { match self { #(#unwrittens,)* } }
            fn headers(&self) -> Vec<(&'static str, String)> { match self { #(#sources,)* } }
            fn internal(&self) -> bool { match self { #(#internals,)* } }
        }
    })
}
