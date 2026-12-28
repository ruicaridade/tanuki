use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Ident, ItemStruct, LitStr, Token, parenthesized};

pub struct Arguments {
    name: Option<LitStr>,
    previous_names: Vec<LitStr>,
    roles: Vec<Ident>,
    built_in: bool,
}

impl Parse for Arguments {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let name = if input.peek(LitStr) { Some(input.parse()?) } else { None };
        let mut found = Self { name, previous_names: Vec::new(), roles: Vec::new(), built_in: false };
        input.parse::<Option<Token![,]>>()?;

        while !input.is_empty() {
            let key: Ident = input.parse()?;

            if key == "built_in" {
                found.built_in = true;
                input.parse::<Option<Token![,]>>()?;
                continue;
            }

            let content;
            parenthesized!(content in input);

            if key == "roles" {
                found.roles.extend(Punctuated::<Ident, Token![,]>::parse_terminated(&content)?);
            } else if key == "previous_names" {
                found.previous_names.extend(Punctuated::<LitStr, Token![,]>::parse_terminated(&content)?);
            } else {
                return Err(syn::Error::new(key.span(), "expected built_in, roles or previous_names"));
            }

            input.parse::<Option<Token![,]>>()?;
        }

        Ok(found)
    }
}

pub fn expand(arguments: Arguments, item: ItemStruct) -> syn::Result<TokenStream> {
    let Arguments { name, previous_names, roles, built_in } = arguments;
    let ident = &item.ident;
    let mut accessors = Vec::new();
    let mut additions = Vec::new();

    for role in &roles {
        let (method, kind) = match role.to_string().as_str() {
            "EventSource" => ("event_source", quote!(EventSource)),
            "TurnSource" => ("turn_source", quote!(TurnSource)),
            "Observer" => ("observer", quote!(Observer)),
            "SkillProvider" => ("skill_provider", quote!(SkillProvider)),
            "RouterHost" => ("router_host", quote!(RouterHost)),
            "IdentitySource" => ("identity_source", quote!(IdentitySource)),
            "Computers" => ("computers", quote!(Computers)),
            "Sandbox" => ("sandbox", quote!(Sandbox)),
            "Runtime" => ("runtime", quote!(Runtime)),
            "HookSource" => ("hook_source", quote!(HookSource)),
            "DashboardRoutes" => ("dashboard_routes", quote!(DashboardRoutes)),
            "DashboardFrontend" => ("dashboard_frontend", quote!(DashboardFrontend)),
            "WorkflowAction" => ("workflow_action", quote!(WorkflowAction)),
            "HealthSource" => ("health_source", quote!(HealthSource)),
            "Integration" => ("integration", quote!(ConnectedPlugin)),
            "ReplyChannel" => {
                additions.push(quote! {
                    ::tanuki::inventory::submit! {
                        ::tanuki::hooks::DeclaredBy {
                            owner: || ::std::any::TypeId::of::<#ident>(),
                            hooks: |owner| ::tanuki::plugin::replies::hooks::<#ident>(
                                owner.downcast().expect("hooks are declared by their owner"),
                            ),
                        }
                    }
                });
                ("reply_channel", quote!(AnswersPeople))
            }
            "Channels" => {
                additions.push(quote! {
                    ::tanuki::plugin::workflow::deliver_through_channels!(#ident);

                    ::tanuki::inventory::submit! {
                        ::tanuki::hooks::DeclaredBy {
                            owner: || ::std::any::TypeId::of::<#ident>(),
                            hooks: |owner| ::tanuki::plugin::channels::hooks::<#ident>(
                                owner.downcast().expect("hooks are declared by their owner"),
                            ),
                        }
                    }
                });
                accessors.push(quote! {
                    fn workflow_action(&self) -> Option<&dyn ::tanuki::plugin::WorkflowAction> {
                        Some(self)
                    }
                });
                ("channels", quote!(Channels))
            }
            "IntegrationAction" => {
                additions.push(quote!(::tanuki::plugin::workflow::deliver_through_integration!(#ident);));
                ("workflow_action", quote!(WorkflowAction))
            }
            _ => return Err(syn::Error::new(role.span(), "unknown plugin role")),
        };

        let method = Ident::new(method, role.span());
        accessors.push(quote! {
            fn #method(&self) -> Option<&dyn ::tanuki::plugin::#kind> {
                Some(self)
            }
        });
    }

    let discovery = name.map(|name| {
        quote! {
            impl ::tanuki::hooks::Owner for #ident {
                fn name(&self) -> &str {
                    #name
                }

                fn previous_names(&self) -> &[&str] {
                    &[#(#previous_names),*]
                }
            }

            ::tanuki::inventory::submit! {
                ::tanuki::plugin::Discovered {
                    name: #name,
                    built_in: #built_in,
                    load: || Ok(::std::sync::Arc::new(<#ident as ::tanuki::plugin::Load>::load()?)),
                }
            }
        }
    });

    Ok(quote! {
        #item

        impl ::tanuki::plugin::Roles for #ident {
            fn crate_name(&self) -> &'static str {
                env!("CARGO_CRATE_NAME")
            }

            #(#accessors)*
        }

        #discovery
        #(#additions)*
    })
}
