use nyagram::prelude::*;

pub struct UserId(pub i64);
impl FromContext for UserId {
    fn from_context(ctx: Context) -> nyagram::BoxFuture<Result<Self>> {
        Box::pin(async move { Ok(Self(ctx.user_id()?)) })
    }
}
