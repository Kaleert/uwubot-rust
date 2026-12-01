//! Атрибутные макросы генерируют собственные адаптеры обработчика без отражения времени выполнения.
use proc_macro::TokenStream;
use syn::{parse_macro_input, Expr, ItemFn, ItemImpl};
mod annotation;
use annotation::{
    controller::expand_controller,
    handler::{expand, Kind},
    parser::RouteArgs,
};
/// Объявляет команду или текстовый триггер, такой как `#[command("/start")]`.
///
/// Аннотировать параметры с помощью `#[arg]` или `#[flag]` для разбора аргументов команд. Отдельной
/// функцией становится фабрика для перехода на `Nyagram::command`.
#[proc_macro_attribute]
pub fn command(attr: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(attr as RouteArgs);
    expand(parse_macro_input!(item as ItemFn), Kind::Command(args))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
/// Объявляет шаблон обратного вызова данных, такой как `#[callback("profile:{id}")]`.
///
/// Используйте `#[var]` на параметре для чтения и разбора соответствующего захвата.
#[proc_macro_attribute]
pub fn callback(attr: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(attr as RouteArgs);
    expand(parse_macro_input!(item as ItemFn), Kind::Callback(args))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
/// Регистрирует обработчика для данного сериализованного состояния FSM. Требуется `fsm`.
#[proc_macro_attribute]
pub fn state(attr: TokenStream, item: TokenStream) -> TokenStream {
    let state = parse_macro_input!(attr as Expr);
    expand(parse_macro_input!(item as ItemFn), Kind::State(state))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Регистрирует приписываемые методы импла в качестве контроллера.
///
/// Передайте экземпляр в `Nyagram::controller`. Дополнительный префикс команды применяется к методам команды
/// контроллера.
#[proc_macro_attribute]
pub fn bot_controller(attr: TokenStream, item: TokenStream) -> TokenStream {
    let mut implementation = parse_macro_input!(item as ItemImpl);
    if !attr.is_empty() {
        let controller = parse_macro_input!(attr as RouteArgs);
        let prefix = controller.path;
        let defaults = controller.options;
        for option in &defaults {
            if !matches!(option,syn::Meta::NameValue(v) if v.path.is_ident("description")||v.path.is_ident("category"))
            {
                return syn::Error::new_spanned(option, "expected description or category")
                    .into_compile_error()
                    .into();
            }
        }
        for item in &mut implementation.items {
            if let syn::ImplItem::Fn(method) = item {
                for attribute in &mut method.attrs {
                    if attribute
                        .path()
                        .segments
                        .last()
                        .is_some_and(|p| p.ident == "command")
                    {
                        let mut args: RouteArgs = match attribute.parse_args() {
                            Ok(v) => v,
                            Err(e) => return e.into_compile_error().into(),
                        };
                        let join = |path: &syn::LitStr| {
                            syn::LitStr::new(
                                format!(
                                    "{} {}",
                                    prefix.value().trim(),
                                    path.value().trim().trim_start_matches('/')
                                )
                                .trim(),
                                path.span(),
                            )
                        };
                        let root_handler = args.path.value().is_empty();
                        args.path = join(&args.path);
                        for default in &defaults {
                            let syn::Meta::NameValue(value) = default else {
                                unreachable!()
                            };
                            if !args
                                .options
                                .iter()
                                .any(|option| option.path() == &value.path)
                            {
                                args.options.push(default.clone());
                            }
                        }
                        for option in &mut args.options {
                            if let syn::Meta::NameValue(value) = option {
                                if value.path.is_ident("aliases") {
                                    if let syn::Expr::Array(array) = &mut value.value {
                                        for value in &mut array.elems {
                                            if let syn::Expr::Lit(lit) = value {
                                                if let syn::Lit::Str(path) = &mut lit.lit {
                                                    if !root_handler {
                                                        *path = join(path);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        let path = args.path;
                        let options = args.options;
                        *attribute = syn::parse_quote!(#[command(#path,#options)]);
                    }
                }
            }
        }
    }
    expand_controller(implementation)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Регистрирует обработчика для Telegram `EventType`, например, `EditedMessage`.
#[proc_macro_attribute]
pub fn event(attr: TokenStream, item: TokenStream) -> TokenStream {
    let kind = parse_macro_input!(attr as Expr);
    expand(parse_macro_input!(item as ItemFn), Kind::Event(kind))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Объявляет имя мастера FSM с использованием методов, помеченных `#[step(number)]`.
///
/// Созданная функция `wizard()` возвращает свои метаданные шага. Требуется `fsm`.
#[proc_macro_attribute]
pub fn scene(attr: TokenStream, item: TokenStream) -> TokenStream {
    let name = parse_macro_input!(attr as syn::LitStr);
    let mut implementation = parse_macro_input!(item as ItemImpl);
    let mut steps = Vec::new();
    let mut step_registrations = Vec::new();
    for item in &mut implementation.items {
        if let syn::ImplItem::Fn(method) = item {
            let conditions: Vec<_> = method
                .attrs
                .iter()
                .filter(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
                .cloned()
                .collect();
            for attribute in &mut method.attrs {
                if attribute.path().is_ident("step") {
                    let number = match attribute
                        .parse_args::<syn::LitInt>()
                        .and_then(|n| n.base10_parse::<u32>())
                    {
                        Ok(n) => n,
                        Err(error) => return error.into_compile_error().into(),
                    };
                    if steps.contains(&number) {
                        return syn::Error::new_spanned(attribute, "duplicate wizard step")
                            .into_compile_error()
                            .into();
                    }
                    steps.push(number);
                    step_registrations
                        .push(quote::quote!(#(#conditions)* { steps.push(#number); }));
                    *attribute = syn::parse_quote!(#[state(::nyagram::fsm::WizardState::new(#name,#number))]);
                }
            }
        }
    }
    if steps.is_empty() {
        return syn::Error::new_spanned(&implementation, "scene needs at least one #[step(n)]")
            .into_compile_error()
            .into();
    }
    match expand_controller(implementation.clone()) {
        Ok(expanded) => {
            let conditions: Vec<_> = implementation
                .attrs
                .iter()
                .filter(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
                .collect();
            let ty = &implementation.self_ty;
            let (generics, _, where_clause) = implementation.generics.split_for_impl();
            quote::quote!(#expanded #(#conditions)* impl #generics #ty #where_clause {pub fn wizard()->::nyagram::Result<::nyagram::fsm::Wizard>{let mut steps=vec![];#(#step_registrations)* ::nyagram::fsm::Wizard::new(#name,steps)}}).into()
        }
        Err(error) => error.into_compile_error().into(),
    }
}

/// Объявляет контроллер меню с `id` и дополнительным `text`.
///
/// Зарегистрируйте контроллер с помощью `Nyagram::menu`.
#[proc_macro_attribute]
pub fn menu(attr: TokenStream, item: TokenStream) -> TokenStream {
    use syn::parse::Parser;
    let values = match syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated
        .parse(attr)
    {
        Ok(v) => v,
        Err(e) => return e.into_compile_error().into(),
    };
    let mut id = None;
    let mut text = syn::LitStr::new("", proc_macro2::Span::call_site());
    for value in values {
        if let syn::Meta::NameValue(value) = value {
            if let syn::Expr::Lit(literal) = value.value {
                if let syn::Lit::Str(string) = literal.lit {
                    if value.path.is_ident("id") {
                        id = Some(string);
                    } else if value.path.is_ident("text") {
                        text = string;
                    } else {
                        return syn::Error::new_spanned(value.path, "expected id or text")
                            .into_compile_error()
                            .into();
                    }
                    continue;
                }
            }
        }
        return syn::Error::new(
            proc_macro2::Span::call_site(),
            "menu expects id and text string literals",
        )
        .into_compile_error()
        .into();
    }
    let Some(id) = id else {
        return syn::Error::new(proc_macro2::Span::call_site(), "menu needs id")
            .into_compile_error()
            .into();
    };
    let mut implementation = parse_macro_input!(item as ItemImpl);
    let mut buttons = Vec::new();
    for item in &mut implementation.items {
        if let syn::ImplItem::Fn(method) = item {
            let conditions: Vec<_> = method
                .attrs
                .iter()
                .filter(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
                .cloned()
                .collect();
            for attribute in &mut method.attrs {
                if attribute.path().is_ident("menu_button") {
                    let mut row = 0u32;
                    let mut label = None;
                    let mut style = quote::quote!(None);
                    if let Err(error) = attribute.parse_nested_meta(|meta| {
                        if meta.path.is_ident("row") {
                            let n: syn::LitInt = meta.value()?.parse()?;
                            row = n.base10_parse()?;
                            Ok(())
                        } else if meta.path.is_ident("text") {
                            label = Some(meta.value()?.parse::<syn::LitStr>()?);
                            Ok(())
                        } else {
                            if meta.path.is_ident("style") {
                                let value = meta.value()?.parse::<syn::LitStr>()?;
                                style = quote::quote!(Some(#value.to_owned()));
                                Ok(())
                            } else {
                                Err(meta.error("expected row, text or style"))
                            }
                        }
                    }) {
                        return error.into_compile_error().into();
                    }
                    let Some(label) = label else {
                        return syn::Error::new_spanned(attribute, "button needs text")
                            .into_compile_error()
                            .into();
                    };
                    let action = method.sig.ident.to_string();
                    let route = syn::LitStr::new(&format!("ui:{}:{action}", id.value()), id.span());
                    *attribute = syn::parse_quote!(#[callback(#route)]);
                    buttons.push(quote::quote!(#(#conditions)* {buttons.push((#row,#label.to_owned(),#action.to_owned(),#style));}));
                }
            }
        }
    }
    match expand_controller(implementation.clone()) {
        Ok(expanded) => {
            let conditions: Vec<_> = implementation
                .attrs
                .iter()
                .filter(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
                .collect();
            let ty = &implementation.self_ty;
            let (generics, _, where_clause) = implementation.generics.split_for_impl();
            quote::quote!(#expanded #(#conditions)* impl #generics ::nyagram::ui::MenuController for #ty #where_clause {fn menu(&self)->::nyagram::Result<::nyagram::ui::Menu>{let mut buttons=vec![];#(#buttons)* ::nyagram::ui::Menu::styled(#id,#text,buttons)}}).into()
        }
        Err(error) => error.into_compile_error().into(),
    }
}

/// Производит анализ командного аргумента для перечня с вариантами единиц.
///
/// Используйте `#[argument(...)]` для настройки принятых правописаний.
#[proc_macro_derive(FromArgument, attributes(argument))]
pub fn derive_argument(item: TokenStream) -> TokenStream {
    let input = parse_macro_input!(item as syn::DeriveInput);
    let name = &input.ident;
    let syn::Data::Enum(data) = &input.data else {
        return syn::Error::new_spanned(&input, "FromArgument requires an enum")
            .into_compile_error()
            .into();
    };
    let mut branches = Vec::new();
    for variant in &data.variants {
        if !matches!(variant.fields, syn::Fields::Unit) {
            return syn::Error::new_spanned(variant, "argument enum variants cannot have fields")
                .into_compile_error()
                .into();
        }
        let ident = &variant.ident;
        let mut value = ident.to_string();
        for attr in &variant.attrs {
            if attr.path().is_ident("argument") {
                if let Err(e) = attr.parse_nested_meta(|meta| {
                    if meta.path.is_ident("rename") {
                        value = meta.value()?.parse::<syn::LitStr>()?.value();
                        Ok(())
                    } else {
                        Err(meta.error("expected rename"))
                    }
                }) {
                    return e.into_compile_error().into();
                }
            }
        }
        branches
            .push(quote::quote!(if value.eq_ignore_ascii_case(#value){return Ok(Self::#ident);}));
    }
    let (generics, ty_generics, where_clause) = input.generics.split_for_impl();
    quote::quote!(impl #generics ::nyagram::FromArgument for #name #ty_generics #where_clause {fn from_argument(value:&str)->::nyagram::Result<Self>{#(#branches)* Err(::nyagram::Error::Argument(format!("unknown {} value: {}",stringify!(#name),value)))}}).into()
}
