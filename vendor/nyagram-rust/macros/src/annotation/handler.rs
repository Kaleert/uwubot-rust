use super::parser::RouteArgs;
use quote::{format_ident, quote};
use syn::{Expr, FnArg, ItemFn, LitStr, Meta, Pat, Type};
/// Вид атрибута, определяющий правила разбора и генерации обработчика.
pub(crate) enum Kind {
    /// Обработчик текстовой команды Telegram.
    Command(RouteArgs),
    /// Обработчик нажатия inline-кнопки по шаблону callback_data.
    Callback(RouteArgs),
    /// Обработчик состояния диалога.
    State(Expr),
    /// Обработчик события Telegram.
    Event(Expr),
}
/// Возвращает имя последнего сегмента пути типа.
///
/// # Параметры
///
/// - `ty` — синтаксическое представление типа Rust.
///
/// # Возвращаемое значение
///
/// Имя последнего сегмента пути типа или `None` для типа без пути.
fn type_name(ty: &Type) -> Option<String> {
    if let Type::Path(p) = ty {
        p.path.segments.last().map(|s| s.ident.to_string())
    } else {
        None
    }
}
/// Извлекает строковый литерал из значения параметра атрибута.
///
/// # Параметры
///
/// - `expr` — выражение, указанное в атрибуте.
///
/// # Возвращаемое значение
///
/// Строковый литерал исходного выражения.
fn literal_string(expr: &Expr) -> syn::Result<LitStr> {
    if let Expr::Lit(lit) = expr {
        if let syn::Lit::Str(s) = &lit.lit {
            return Ok(s.clone());
        }
    }
    Err(syn::Error::new_spanned(expr, "expected a string literal"))
}
/// Проверяет, допустимо ли имя команды Telegram.
///
/// # Параметры
///
/// - `path` — имя команды без начального слеша.
///
/// # Возвращаемое значение
///
/// Значение `true`, если имя удовлетворяет ограничениям команд Telegram.
fn valid_command(path: &str) -> bool {
    !path.is_empty()
        && path.trim() == path
        && !path.contains("  ")
        && !path.chars().any(char::is_control)
        && path != "/"
        && (!path.starts_with('/') || !path.contains('@'))
}
/// Извлекает имена переменных из шаблона callback_data.
///
/// # Параметры
///
/// - `path` — путь, используемый при выполнении операции.
///
/// # Возвращаемое значение
///
/// Набор имён переменных шаблона без повторений.
fn callback_vars(path: &LitStr) -> syn::Result<std::collections::HashSet<String>> {
    let mut vars = std::collections::HashSet::new();
    let value = path.value();
    let mut chars = value.chars();
    if value.is_empty() {
        return Err(syn::Error::new_spanned(path, "empty callback pattern"));
    }
    while let Some(c) = chars.next() {
        if c == '{' {
            let mut name = String::new();
            let mut closed = false;
            for c in chars.by_ref() {
                if c == '}' {
                    closed = true;
                    break;
                }
                if !c.is_ascii_alphanumeric() && c != '_' {
                    return Err(syn::Error::new_spanned(path, "invalid callback variable"));
                }
                name.push(c);
            }
            if !closed || name.is_empty() || !vars.insert(name) {
                return Err(syn::Error::new_spanned(
                    path,
                    "invalid or duplicate callback variable",
                ));
            }
        } else if c == '}' {
            return Err(syn::Error::new_spanned(path, "unmatched callback brace"));
        }
    }
    Ok(vars)
}
/// Разбирает атрибут и генерирует метаданные обработчика и адаптер вызова.
///
/// # Параметры
///
/// - `function` — синтаксическое представление функции обработчика.
/// - `kind` — вид генерируемого обработчика.
///
/// # Возвращаемое значение
///
/// Сгенерированные токены обработчика для свободной функции.
pub(crate) fn expand(mut function: ItemFn, kind: Kind) -> syn::Result<proc_macro2::TokenStream> {
    expand_adapter(&mut function, kind, false)
}

/// Генерирует преобразование контекста и аргументов для вызова функции пользователя.
///
/// # Параметры
///
/// - `function` — синтаксическое представление функции обработчика.
/// - `kind` — вид генерируемого обработчика.
/// - `controller` — признак метода контроллера.
///
/// # Возвращаемое значение
///
/// Сгенерированные токены адаптера и метаданных обработчика.
pub(crate) fn expand_adapter(
    function: &mut ItemFn,
    kind: Kind,
    controller: bool,
) -> syn::Result<proc_macro2::TokenStream> {
    if function.sig.asyncness.is_none()
        || !function.sig.generics.params.is_empty()
        || function.sig.variadic.is_some()
        || function.sig.unsafety.is_some()
    {
        return Err(syn::Error::new_spanned(
            &function.sig,
            "handlers must be safe async functions without generics",
        ));
    }
    let name = function.sig.ident.clone();
    let visibility = function.vis.clone();
    let mut builders = Vec::new();
    let mut retained = Vec::new();
    for attr in std::mem::take(&mut function.attrs) {
        if attr.path().is_ident("execution") {
            let mode: syn::Path = attr.parse_args()?;
            builders.push(quote!(.execution(#mode)));
        } else if attr.path().is_ident("permission") {
            let permission: LitStr = attr.parse_args()?;
            builders.push(quote!(.permission(#permission)));
        } else if attr.path().is_ident("level") {
            let mut min: i32 = 0;
            let mut max: i32 = i32::MAX;
            let mut denied = quote!(::nyagram::security::AccessDeniedAction::Notify);
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("action") {
                    let value: syn::Path = meta.value()?.parse()?;
                    denied = quote!(#value);
                    return Ok(());
                }
                let value: syn::LitInt = meta.value()?.parse()?;
                if meta.path.is_ident("min") {
                    min = value.base10_parse()?;
                    Ok(())
                } else if meta.path.is_ident("max") {
                    max = value.base10_parse()?;
                    Ok(())
                } else {
                    Err(meta.error("expected min or max"))
                }
            })?;
            if min > max {
                return Err(syn::Error::new_spanned(
                    attr,
                    "minimum level exceeds maximum",
                ));
            }
            builders.push(quote!(.level(#min, #max).denied_action(#denied)));
        } else if attr.path().is_ident("rate_limit") {
            let mut calls = None;
            let mut per = None;
            let mut scope = quote!(::nyagram::security::RateLimitScope::User);
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("calls") {
                    let n: syn::LitInt = meta.value()?.parse()?;
                    let value: usize = n.base10_parse()?;
                    if value == 0 {
                        return Err(meta.error("calls must be positive"));
                    }
                    calls = Some(n);
                    Ok(())
                } else if meta.path.is_ident("per") {
                    let s: LitStr = meta.value()?.parse()?;
                    let value = s.value();
                    let split = value
                        .find(|c: char| !c.is_ascii_digit())
                        .unwrap_or(value.len());
                    let n: u64 = value[..split]
                        .parse()
                        .map_err(|_| meta.error("invalid duration"))?;
                    let multiplier = match &value[split..] {
                        "s" | "" => 1,
                        "m" => 60,
                        "h" => 3600,
                        "d" => 86400,
                        _ => return Err(meta.error("use s, m, h or d")),
                    };
                    let seconds = n
                        .checked_mul(multiplier)
                        .filter(|n| *n > 0)
                        .ok_or_else(|| meta.error("duration must be positive and fit u64"))?;
                    per = Some(seconds);
                    Ok(())
                } else if meta.path.is_ident("scope") {
                    let value: syn::Path = meta.value()?.parse()?;
                    scope = quote!(#value);
                    Ok(())
                } else {
                    Err(meta.error("expected calls, per or scope"))
                }
            })?;
            let calls = calls.ok_or_else(|| syn::Error::new_spanned(&attr, "missing calls"))?;
            let per = per.ok_or_else(|| syn::Error::new_spanned(&attr, "missing per"))?;
            builders.push(quote!(.rate_limit(#calls, ::std::time::Duration::from_secs(#per)).rate_scope(#scope)));
        } else {
            retained.push(attr);
        }
    }
    let is_command = matches!(kind, Kind::Command(_));
    let mut vars = std::collections::HashSet::new();
    match &kind {
        Kind::Command(args) | Kind::Callback(args) => {
            let path = &args.path;
            if is_command {
                if !valid_command(&path.value()) {
                    return Err(syn::Error::new_spanned(
                        path,
                        "invalid command path; use /command or /command subcommand",
                    ));
                }
            } else {
                vars = callback_vars(path)?;
            }
            for meta in &args.options {
                match meta {
                    Meta::NameValue(value) if value.path.is_ident("hidden") && is_command => {
                        let Expr::Lit(literal) = &value.value else {
                            return Err(syn::Error::new_spanned(value, "hidden must be a boolean"));
                        };
                        let syn::Lit::Bool(hidden) = &literal.lit else {
                            return Err(syn::Error::new_spanned(value, "hidden must be a boolean"));
                        };
                        builders.push(quote!(.hidden(#hidden)));
                    }
                    Meta::NameValue(value) if value.path.is_ident("category") && is_command => {
                        let s = literal_string(&value.value)?;
                        builders.push(quote!(.category(#s)));
                    }
                    Meta::NameValue(value) if value.path.is_ident("description") => {
                        let s = literal_string(&value.value)?;
                        builders.push(quote!(.description(#s)));
                    }
                    Meta::NameValue(value) if value.path.is_ident("aliases") && is_command => {
                        if let Expr::Array(array) = &value.value {
                            let mut aliases = Vec::new();
                            for expr in &array.elems {
                                let s = literal_string(expr)?;
                                if !valid_command(&s.value()) {
                                    return Err(syn::Error::new_spanned(
                                        s,
                                        "invalid command alias",
                                    ));
                                }
                                aliases.push(s);
                            }
                            builders.push(quote!(.aliases(&[#(#aliases),*])));
                        } else {
                            return Err(syn::Error::new_spanned(
                                value,
                                "aliases must be an array of strings",
                            ));
                        }
                    }
                    _ => return Err(syn::Error::new_spanned(meta, "unsupported route option")),
                }
            }
        }
        Kind::State(_) | Kind::Event(_) => {}
    };
    let mut flag_extract = Vec::new();
    let mut extract = Vec::new();
    let mut arguments = Vec::new();
    let mut optional_seen = false;
    let mut rest_seen = false;
    let mut flag_names = std::collections::HashSet::new();
    let mut short_names = std::collections::HashSet::new();
    let mut positional_usage = Vec::new();
    let mut flag_usage = Vec::new();
    for arg in &mut function.sig.inputs {
        let FnArg::Typed(arg) = arg else {
            return Err(syn::Error::new_spanned(
                arg,
                "handler methods require #[bot_controller] on their impl",
            ));
        };
        let Pat::Ident(pattern) = arg.pat.as_ref() else {
            return Err(syn::Error::new_spanned(&arg.pat, "use a named parameter"));
        };
        let ident = &pattern.ident;
        let ty = &arg.ty;
        let label = ident.to_string().trim_start_matches("r#").to_owned();
        if label.starts_with("__nyagram_") {
            return Err(syn::Error::new_spanned(
                ident,
                "parameter names starting with __nyagram_ are reserved",
            ));
        }
        let validation = arg
            .attrs
            .iter()
            .find(|attr| attr.path().is_ident("validate"))
            .cloned();
        arg.attrs.retain(|attr| !attr.path().is_ident("validate"));
        let helpers: Vec<_> = arg
            .attrs
            .iter()
            .filter(|a| {
                a.path().is_ident("arg")
                    || a.path().is_ident("var")
                    || a.path().is_ident("flag")
                    || a.path().is_ident("session_data")
            })
            .cloned()
            .collect();
        if helpers.len() > 1 {
            return Err(syn::Error::new_spanned(
                arg,
                "only one extraction attribute is allowed",
            ));
        }
        arg.attrs.retain(|a| {
            !a.path().is_ident("arg")
                && !a.path().is_ident("var")
                && !a.path().is_ident("flag")
                && !a.path().is_ident("session_data")
        });
        let type_name = type_name(ty).unwrap_or_default();
        if let Some(helper) = helpers.first() {
            if helper.path().is_ident("session_data") {
                let key: LitStr = helper.parse_args()?;
                if type_name == "Option" {
                    extract.push(
                        quote!(let #ident:#ty=__nyagram_ctx.session::<()>()?.data(#key).await?;),
                    );
                } else {
                    extract.push(quote!(let #ident:#ty=__nyagram_ctx.session::<()>()?.data(#key).await?.ok_or(::nyagram::Error::MissingContext("session data"))?;));
                }
            } else if helper.path().is_ident("flag") {
                if !is_command || type_name != "bool" {
                    return Err(syn::Error::new_spanned(
                        helper,
                        "flags require a bool parameter on a command",
                    ));
                }
                let mut short = None;
                if !matches!(helper.meta, Meta::Path(_)) {
                    helper.parse_nested_meta(|meta| {
                        if meta.path.is_ident("short") {
                            let c: syn::LitChar = meta.value()?.parse()?;
                            if !c.value().is_ascii_alphabetic() {
                                return Err(meta.error("short flag must be an ASCII letter"));
                            }
                            short = Some(c);
                            Ok(())
                        } else {
                            Err(meta.error("expected short = 'f'"))
                        }
                    })?;
                }
                if !flag_names.insert(label.clone())
                    || short
                        .as_ref()
                        .is_some_and(|s| !short_names.insert(s.value()))
                {
                    return Err(syn::Error::new_spanned(helper, "duplicate flag"));
                }
                let long = label.replace('_', "-");
                flag_usage.push(match &short {
                    Some(s) => format!("[-{}]", s.value()),
                    None => format!("[--{long}]"),
                });
                let short = match short {
                    Some(s) => quote!(Some(#s)),
                    None => quote!(None),
                };
                flag_extract.push(quote!(let #ident: #ty = __nyagram_args.flag(#long, #short)?;));
            } else if helper.path().is_ident("var") {
                if !matches!(kind, Kind::Callback(_)) || !vars.contains(&label) {
                    return Err(syn::Error::new_spanned(
                        helper,
                        "#[var] must name a variable in the callback pattern",
                    ));
                }
                if !matches!(helper.meta, Meta::Path(_)) {
                    return Err(syn::Error::new_spanned(helper, "#[var] takes no options"));
                }
                extract.push(quote!(let #ident: #ty = __nyagram_ctx.variable(#label)?;));
            } else {
                if !is_command {
                    return Err(syn::Error::new_spanned(
                        helper,
                        "#[arg] is only valid on commands",
                    ));
                }
                if !matches!(helper.meta, Meta::Path(_)) {
                    return Err(syn::Error::new_spanned(helper, "#[arg] takes no options"));
                }
                if rest_seen {
                    return Err(syn::Error::new_spanned(
                        arg,
                        "positional arguments cannot follow a Vec argument",
                    ));
                }
                if type_name == "Vec" {
                    rest_seen = true;
                    positional_usage.push(format!("[{label}...]"));
                    extract.push(quote!(let #ident:#ty=__nyagram_args.rest()?;));
                } else if type_name == "Option" {
                    positional_usage.push(format!("[{label}]"));
                    optional_seen = true;
                    extract.push(quote!(let #ident: #ty = __nyagram_args.optional()?;));
                } else {
                    positional_usage.push(format!("<{label}>"));
                    if optional_seen {
                        return Err(syn::Error::new_spanned(
                            arg,
                            "required arguments cannot follow optional arguments",
                        ));
                    }
                    extract.push(quote!(let #ident: #ty = __nyagram_args.required(#label)?;));
                }
            }
        } else {
            extract.push(quote!(let #ident: #ty = <#ty as ::nyagram::FromContext>::from_context(__nyagram_ctx.clone()).await?;));
        }

        if let Some(validation) = validation {
            let mut min = 0usize;
            let mut max = usize::MAX;
            let mut pattern = None;
            validation.parse_nested_meta(|meta| {
                if meta.path.is_ident("min") {
                    let n: syn::LitInt = meta.value()?.parse()?;
                    min = n.base10_parse()?;
                    Ok(())
                } else if meta.path.is_ident("max") {
                    let n: syn::LitInt = meta.value()?.parse()?;
                    max = n.base10_parse()?;
                    Ok(())
                } else if meta.path.is_ident("pattern") {
                    pattern = Some(meta.value()?.parse::<syn::LitStr>()?);
                    Ok(())
                } else {
                    Err(meta.error("expected min, max or pattern"))
                }
            })?;
            if min > max {
                return Err(syn::Error::new_spanned(
                    validation,
                    "minimum length exceeds maximum",
                ));
            }
            let pattern = match pattern {
                Some(pattern) => quote!(Some(#pattern)),
                None => quote!(None),
            };
            extract.push(quote!(::nyagram::validation::ValidateArgument::validate_argument(&#ident,#min,#max,#pattern)?;));
        }
        arguments.push(ident.clone());
    }
    if let Kind::Command(args) = &kind {
        let usage = std::iter::once(args.path.value())
            .chain(positional_usage)
            .chain(flag_usage)
            .collect::<Vec<_>>()
            .join(" ");
        builders.push(quote!(.usage(#usage)));
    }
    let inner = format_ident!("__nyagram_handler_{}", name);
    function.sig.ident = inner.clone();
    function.vis = syn::Visibility::Inherited;
    let body = quote! {
        let mut __nyagram_args = __nyagram_ctx.arguments();
        #(#flag_extract)* #(#extract)*
        __nyagram_args.finish()?;
    };
    let closure = if controller {
        quote!(move |__nyagram_ctx: ::nyagram::Context| {
            let __nyagram_controller = ::std::sync::Arc::clone(&__nyagram_controller);
            async move {
                #body
                ::nyagram::command::IntoResponse::respond(__nyagram_controller.#name(#(#arguments),*).await,__nyagram_ctx).await
            }
        })
    } else {
        quote!(|__nyagram_ctx: ::nyagram::Context| async move {
            #body
            ::nyagram::command::IntoResponse::respond(#inner(#(#arguments),*).await,__nyagram_ctx).await
        })
    };
    let factory = match kind {
        Kind::Command(args) => {
            let p = args.path;
            quote!(::nyagram::Handler::command(#p, #closure))
        }
        Kind::Callback(args) => {
            let p = args.path;
            quote!(::nyagram::Handler::callback(#p, #closure))
        }
        Kind::State(expr) => quote!(::nyagram::Handler::state(#expr, #closure)),
        Kind::Event(expr) => quote!(::nyagram::Handler::event(#expr,#closure)),
    };
    if controller {
        Ok(quote!(#factory #(#builders)*))
    } else {
        Ok(
            quote!(#(#retained)* #visibility fn #name() -> ::nyagram::Handler { #function #factory #(#builders)* }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::controller::expand_controller;
    fn command_args(value: &str) -> Kind {
        Kind::Command(syn::parse_str::<RouteArgs>(value).unwrap())
    }
    #[test]
    fn controllers_reject_unsupported_receivers() {
        for receiver in ["", "self", "&mut self", "self: ::std::sync::Arc<Self>"] {
            let item = syn::parse_str(&format!(
                "impl Example {{ #[command(\"/x\")] async fn route({receiver}) -> Result<()> {{ Ok(()) }} }}"
            )).unwrap();
            let error = expand_controller(item).unwrap_err();
            assert!(error.to_string().contains("require &self"));
        }
    }
    #[test]
    fn controllers_reject_trait_impls_empty_impls_and_multiple_routes() {
        let trait_impl = syn::parse_quote!(impl ExampleTrait for Example {});
        assert!(expand_controller(trait_impl)
            .unwrap_err()
            .to_string()
            .contains("inherent impl"));
        let empty = syn::parse_quote!(impl Example { fn helper(&self) {} });
        assert!(expand_controller(empty)
            .unwrap_err()
            .to_string()
            .contains("at least one"));
        let duplicate = syn::parse_quote!(impl Example {
            #[command("/x")]
            #[callback("x")]
            async fn route(&self) -> Result<()> { Ok(()) }
        });
        assert!(expand_controller(duplicate)
            .unwrap_err()
            .to_string()
            .contains("exactly one"));
    }
    #[test]
    fn controller_handlers_reuse_argument_and_async_validation() {
        let invalid = syn::parse_quote!(impl Example {
            #[callback("user:{id}")]
            async fn route(&self, #[var] other: i64) -> Result<()> { Ok(()) }
        });
        assert!(expand_controller(invalid)
            .unwrap_err()
            .to_string()
            .contains("must name a variable"));
        let sync = syn::parse_quote!(impl Example {
            #[command("/x")]
            fn route(&self) -> Result<()> { Ok(()) }
        });
        assert!(expand_controller(sync)
            .unwrap_err()
            .to_string()
            .contains("async functions"));
    }
    #[test]
    fn rejects_invalid_command_routes() {
        let function = syn::parse_quote!(
            async fn invalid(ctx: Context) -> Result<()> {
                Ok(())
            }
        );
        assert!(expand(function, command_args("\"/\"")).is_err());
    }
    #[test]
    fn rejects_unknown_callback_variables() {
        let function = syn::parse_quote!(
            async fn invalid(#[var] other: i64) -> Result<()> {
                Ok(())
            }
        );
        let kind = Kind::Callback(syn::parse_str("\"profile:{id}\"").unwrap());
        assert!(expand(function, kind).is_err());
    }
    #[test]
    fn rejects_sync_and_generic_handlers() {
        let sync = syn::parse_quote!(
            fn invalid() -> Result<()> {
                Ok(())
            }
        );
        assert!(expand(sync, command_args("\"/x\"")).is_err());
        let generic = syn::parse_quote!(
            async fn invalid<T>() -> Result<()> {
                Ok(())
            }
        );
        assert!(expand(generic, command_args("\"/x\"")).is_err());
    }
    #[test]
    fn rejects_non_bool_flags_and_bad_argument_order() {
        let flag = syn::parse_quote!(
            async fn invalid(#[flag] force: String) -> Result<()> {
                Ok(())
            }
        );
        assert!(expand(flag, command_args("\"/x\"")).is_err());
        let optional = syn::parse_quote!(
            async fn invalid(#[arg] first: Option<i64>, #[arg] second: i64) -> Result<()> {
                Ok(())
            }
        );
        assert!(expand(optional, command_args("\"/x\"")).is_err());
    }
    #[test]
    fn rejects_zero_rate_limits_and_invalid_callback_patterns() {
        let function = syn::parse_quote!(
            #[rate_limit(calls = 0, per = "1m")]
            async fn invalid() -> Result<()> {
                Ok(())
            }
        );
        assert!(expand(function, command_args("\"/x\"")).is_err());
        assert!(callback_vars(&syn::parse_quote!("x:{id}:{id}")).is_err());
        assert!(callback_vars(&syn::parse_quote!("x:prefix{id")).is_err());
    }
}
