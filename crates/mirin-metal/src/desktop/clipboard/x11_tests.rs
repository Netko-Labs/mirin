use super::*;

#[test]
fn private_selection_preserves_html_and_text() {
    if std::env::var_os("DISPLAY").is_none() {
        return;
    }
    let client = || {
        let mut client = Client::new().unwrap();
        let name = format!("_MIRIN_TEST_CLIPBOARD_{}", std::process::id());
        client.atoms.CLIPBOARD = client
            .conn
            .intern_atom(false, name.as_bytes())
            .unwrap()
            .reply()
            .unwrap()
            .atom;
        client
    };
    let html = "<b>抹茶</b>";
    let text = "抹茶";
    client()
        .publish(
            Transfer::WriteHtml {
                html: html.into(),
                text: text.into(),
            },
            Offer::reserve().unwrap(),
        )
        .unwrap();
    assert_eq!(
        client()
            .request(Format::Html)
            .unwrap()
            .receive()
            .unwrap()
            .unwrap(),
        html.as_bytes()
    );
    let reader = client();
    let target = reader.atoms.UTF8_STRING;
    assert_eq!(
        reader
            .convert(target, text.len())
            .unwrap()
            .receive()
            .unwrap()
            .unwrap(),
        text.as_bytes()
    );
    assert!(client().convert(target, 2).unwrap().receive().is_err());
    let png = super::super::super::test_image();
    client()
        .publish(Transfer::WriteImage(png.clone()), Offer::reserve().unwrap())
        .unwrap();
    assert_eq!(
        client().request(Format::Png).unwrap().receive().unwrap(),
        Some(png)
    );
    assert_eq!(
        client().request(Format::Html).unwrap().receive().unwrap(),
        None
    );
    let end = client();
    end.conn
        .set_selection_owner(NONE, end.atoms.CLIPBOARD, CURRENT_TIME)
        .unwrap()
        .check()
        .unwrap();
}
