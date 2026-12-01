use syn::{
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
    LitStr, Meta, Token,
};
/// Разобранные аргументы атрибута маршрута.
pub(crate) struct RouteArgs {
    /// Необязательный путь или позиционное имя маршрута.
    pub(crate) path: LitStr,
    /// Именованные настройки обработчика маршрута.
    pub(crate) options: Punctuated<Meta, Token![,]>,
}
impl Parse for RouteArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let path = input.parse()?;
        let options = if input.is_empty() {
            Punctuated::new()
        } else {
            input.parse::<Token![,]>()?;
            Punctuated::parse_terminated(input)?
        };
        Ok(Self { path, options })
    }
}
