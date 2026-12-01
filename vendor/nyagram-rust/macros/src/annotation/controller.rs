use super::handler::{expand_adapter, Kind};
use quote::quote;
use syn::{FnArg, ImplItem, ItemFn, ItemImpl};
/// Читает имя маршрута из атрибута контроллера.
///
/// # Параметры
///
/// - `attr` — атрибут контроллера с необязательным именем маршрута.
///
/// # Возвращаемое значение
///
/// Заданное в атрибуте имя маршрута или `None`, если имя опущено.
fn route_name(attr: &syn::Attribute) -> Option<String> {
    let name = attr.path().segments.last()?.ident.to_string();
    matches!(name.as_str(), "command" | "callback" | "state" | "event").then_some(name)
}

/// Разбирает атрибут контроллера и формирует регистрацию его обработчиков.
///
/// # Параметры
///
/// - `implementation` — блок реализации контроллера с методами.
///
/// # Возвращаемое значение
///
/// Сгенерированная реализация регистрации обработчиков контроллера.
pub(crate) fn expand_controller(
    mut implementation: ItemImpl,
) -> syn::Result<proc_macro2::TokenStream> {
    if implementation.trait_.is_some() || implementation.unsafety.is_some() {
        return Err(syn::Error::new_spanned(
            &implementation,
            "#[bot_controller] requires a safe inherent impl",
        ));
    }
    let mut registrations = Vec::new();
    for item in &mut implementation.items {
        let ImplItem::Fn(method) = item else {
            continue;
        };
        let routes: Vec<_> = method
            .attrs
            .iter()
            .filter_map(|attr| route_name(attr).map(|name| (attr.clone(), name)))
            .collect();
        if routes.is_empty() {
            continue;
        }
        if routes.len() > 1 {
            return Err(syn::Error::new_spanned(
                &method.sig,
                "a controller method must have exactly one route attribute",
            ));
        }
        let receiver = method.sig.receiver().ok_or_else(|| {
            syn::Error::new_spanned(&method.sig, "controller handlers require &self")
        })?;
        if receiver.reference.is_none()
            || receiver.mutability.is_some()
            || receiver.colon_token.is_some()
        {
            return Err(syn::Error::new_spanned(
                receiver,
                "controller handlers require &self; use interior mutability for shared state",
            ));
        }
        let (attribute, name) = &routes[0];
        let kind = match name.as_str() {
            "command" => Kind::Command(attribute.parse_args()?),
            "callback" => Kind::Callback(attribute.parse_args()?),
            "state" => Kind::State(attribute.parse_args()?),
            "event" => Kind::Event(attribute.parse_args()?),
            _ => unreachable!(),
        };
        let conditions: Vec<_> = method
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("cfg") || attr.path().is_ident("cfg_attr"))
            .cloned()
            .collect();
        let mut function = ItemFn {
            attrs: method
                .attrs
                .iter()
                .filter(|attr| route_name(attr).is_none())
                .cloned()
                .collect(),
            vis: method.vis.clone(),
            sig: method.sig.clone(),
            block: Box::new(method.block.clone()),
        };
        function.sig.inputs = function
            .sig
            .inputs
            .into_iter()
            .filter(|arg| !matches!(arg, FnArg::Receiver(_)))
            .collect();
        let adapter = expand_adapter(&mut function, kind, true)?;
        // Keep methods callable as ordinary methods, without macro-only helper attributes.
        method.attrs.retain(|attr| {
            route_name(attr).is_none()
                && !attr.path().is_ident("execution")
                && !attr.path().is_ident("permission")
                && !attr.path().is_ident("rate_limit")
                && !attr.path().is_ident("level")
        });
        for arg in &mut method.sig.inputs {
            if let FnArg::Typed(arg) = arg {
                arg.attrs.retain(|attr| {
                    !attr.path().is_ident("validate")
                        && !attr.path().is_ident("session_data")
                        && !attr.path().is_ident("arg")
                        && !attr.path().is_ident("var")
                        && !attr.path().is_ident("flag")
                });
            }
        }
        registrations.push(quote! {
            #(#conditions)*
            {
                let __nyagram_controller = ::std::sync::Arc::clone(&self);
                __nyagram_handlers.push(#adapter);
            }
        });
    }
    if registrations.is_empty() {
        return Err(syn::Error::new_spanned(
            &implementation,
            "controller must contain at least one #[command], #[callback] or #[state] method",
        ));
    }
    let ty = &implementation.self_ty;
    let (impl_generics, _, where_clause) = implementation.generics.split_for_impl();
    let conditions: Vec<_> = implementation
        .attrs
        .iter()
        .filter(|attr| attr.path().is_ident("cfg") || attr.path().is_ident("cfg_attr"))
        .collect();
    Ok(quote! {
        #implementation
        #(#conditions)*
        impl #impl_generics ::nyagram::BotController for #ty #where_clause {
            fn handlers(self: ::std::sync::Arc<Self>) -> ::std::vec::Vec<::nyagram::Handler> {
                let mut __nyagram_handlers = ::std::vec::Vec::new();
                #(#registrations)*
                __nyagram_handlers
            }
        }
    })
}
