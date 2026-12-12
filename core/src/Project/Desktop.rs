use super::*;
use crate::Platform::Desktop::{Notify, Page};
/// Bytes of a page's document that a Session reads.
const Document: usize = 65_536;

/// The document of a page, as a Session in a folder reads it.
pub(crate) async fn Read(Args: &Value) -> io::Result<Value> {
    let mut Read = Page::New(Arg(Args, "Url")?)?.Render().await?;
    // The model reads the first part of a long document.
    if let Some(Dom) = Read["Dom"].as_str()
        && Dom.len() > Document
    {
        let mut End = Document;
        while !Dom.is_char_boundary(End) {
            End -= 1;
        }
        Read["Dom"] = json!(&Dom[..End]);
        Read["Truncated"] = json!(true);
    }
    Ok(Read)
}
pub(crate) async fn Told(Args: &Value) -> io::Result<Value> {
    Notify(Arg(Args, "Message")?).await
}
