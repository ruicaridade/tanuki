mod event;
mod failure;
mod hooks;
mod plugin;
mod schema;
mod service;
mod syntax;
mod tools;

use proc_macro::TokenStream;
use syn::{Error, parse_macro_input};

fn expand(result: syn::Result<proc_macro2::TokenStream>) -> TokenStream {
    result.unwrap_or_else(Error::into_compile_error).into()
}

#[proc_macro_attribute]
pub fn event(arguments: TokenStream, item: TokenStream) -> TokenStream {
    let arguments = parse_macro_input!(arguments as event::Arguments);
    expand(event::expand(arguments, parse_macro_input!(item)))
}

#[proc_macro_attribute]
pub fn schema(_: TokenStream, item: TokenStream) -> TokenStream {
    expand(schema::expand(parse_macro_input!(item)))
}

#[proc_macro_derive(Failure, attributes(failure))]
pub fn failure(item: TokenStream) -> TokenStream {
    expand(failure::expand(parse_macro_input!(item)))
}

#[proc_macro_attribute]
pub fn plugin(arguments: TokenStream, item: TokenStream) -> TokenStream {
    let arguments = parse_macro_input!(arguments as plugin::Arguments);
    expand(plugin::expand(arguments, parse_macro_input!(item)))
}

#[proc_macro_attribute]
pub fn hooks(_: TokenStream, item: TokenStream) -> TokenStream {
    expand(hooks::expand(parse_macro_input!(item)))
}

#[proc_macro_attribute]
pub fn tools(arguments: TokenStream, item: TokenStream) -> TokenStream {
    let arguments = parse_macro_input!(arguments as tools::Arguments);
    expand(tools::expand(arguments, parse_macro_input!(item)))
}

#[proc_macro_attribute]
pub fn provider(_: TokenStream, item: TokenStream) -> TokenStream {
    expand(service::expand_provider(parse_macro_input!(item)))
}

#[proc_macro_derive(Service, attributes(service))]
pub fn service(item: TokenStream) -> TokenStream {
    expand(service::expand_service(parse_macro_input!(item)))
}
