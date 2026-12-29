use super::*;
use serde_json::json;

#[test]
fn endpoints_are_ad_free_and_encode_the_raw_search_once() {
    let c = Client::new("test-key").unwrap();
    let trending = c.list_url(Kind::Sticker, "", 1);
    assert_eq!(
        trending.as_str(),
        "https://api.klipy.com/api/v1/test-key/stickers/trending?page=1&per_page=8&locale=cz&content_filter=high"
    );
    let query = "káva & čaj? #1+2";
    let url = c.list_url(Kind::Gif, query, 2);
    assert_eq!(url.path(), "/api/v1/test-key/gifs/search");
    let params: Vec<_> = url.query_pairs().collect();
    assert_eq!(params.len(), 5);
    assert_eq!(params[2].1, "cs_CZ");
    assert_eq!(params[4].0, "q");
    assert_eq!(params[4].1, query);
    assert_eq!(
        c.endpoint(Kind::Meme, "items").path(),
        "/api/v1/test-key/static-memes/items"
    );
}

#[test]
fn only_one_bounded_identifier_is_allowed() {
    for bad in [
        "",
        "a,b",
        "a?b",
        "a/b",
        "foo bar",
        "a\nb",
        "%20",
        "..",
        &"a".repeat(257),
    ] {
        assert!(Id::new(Kind::Gif, bad).is_none());
        assert!(!valid_key(bad));
    }
    let gif = Id::new(Kind::Gif, "hello-hi-662").unwrap();
    let preserved: Id = serde_json::from_slice(&serde_json::to_vec(&gif).unwrap()).unwrap();
    assert_eq!(preserved, gif);
    assert_ne!(gif, Id::new(Kind::Sticker, "hello-hi-662").unwrap());
}

#[test]
fn list_keeps_order_and_picks_small_stills_before_animations() {
    let data = json!({
        "result":true,
        "data":{"current_page":1, "per_page":8, "has_next":true, "data":[
            {"id":8041071659142944_u64, "type":"gif", "slug":"hello-hi-662",
             "title":"Hello", "username":"Artist", "source":"Studio", "file":{
                "hd":{"gif":{"url":"https://static.klipy.com/large.gif","size":4001918}},
                "sm":{"gif":{"url":"https://static1.klipy.com/small.gif?ref=it%2BX","size":246810}},
                "xs":{"jpg":{"url":"https://static2.klipy.com/still.jpg","size":3200}}
             }},
            {"slug":"another", "type":"gif","file":{
                "sm":{"gif":{"url":"https://static.klipy.com/large.gif","size":9999999}},
                "xs":{"gif":{"url":"https://static.klipy.com/xs.gif"}}
            }}
        ]}
    });
    let result = parse_page(Kind::Gif, 200, &serde_json::to_vec(&data).unwrap()).unwrap();
    assert!(result.more);
    let [first, second] = result.items.as_slice() else {
        panic!()
    };
    assert_eq!(first.title, "Hello");
    assert_eq!(first.attribution, "Artist · Studio");
    assert_eq!(first.thumbnail.as_ref().unwrap().path(), "/still.jpg");
    assert_eq!(
        first.full.as_ref().unwrap().as_str(),
        "https://static1.klipy.com/small.gif?ref=it%2BX"
    );
    assert_eq!(second.id.slug, "another");
    assert_eq!(second.full.as_ref().unwrap().path(), "/xs.gif");
}

#[test]
fn supports_sticker_and_static_meme_items_without_pagination() {
    for (kind, tag) in [
        (Kind::Meme, "static-meme"),
        (Kind::Meme, "static_meme"),
        (Kind::Sticker, "sticker"),
    ] {
        let json = json!({"result":true,"data":{"data":[
            {"slug":"3-am-video-game","type":tag,"file":{
                "hd":{"png":{"url":"https://static.klipy.com/hd.png"}},
                "xs":{"png":{"url":"https://static.klipy.com/xs.png"}}
            }}
        ]}});
        let response = serde_json::to_vec(&json).unwrap();
        let page = parse_page(kind, 200, &response).unwrap();
        assert!(!page.more);
        assert_eq!(page.items[0].id.kind, kind);
        assert_eq!(page.items[0].thumbnail.as_ref().unwrap().path(), "/xs.png");
        if kind == Kind::Meme {
            assert_eq!(page.items[0].full.as_ref().unwrap().path(), "/hd.png");
        }
        assert!(parse_page(Kind::Gif, 200, &response).is_err());
    }
}

#[test]
fn refuses_ads_and_does_not_echo_provider_errors() {
    let ads = br#"{"result":true,"data":{"data":[{"type":"ad","content":"<html>"}]}}"#;
    let error = parse_page(Kind::Meme, 200, ads).err().unwrap();
    assert!(error.contains("reklamy"));
    let invalid = br#"{"result":false,"errors":{"message":["The provided API key is invalid."]}}"#;
    assert_eq!(
        parse_page(Kind::Gif, 404, invalid).err().unwrap(),
        KEY_ERROR
    );
    let other = br#"{"result":false,"errors":{"message":["private query"]}}"#;
    for status in [200, 302, 401, 403, 404, 429, 500] {
        assert!(
            !parse_page(Kind::Gif, status, other)
                .err()
                .unwrap()
                .contains("private")
        );
    }
}

#[test]
fn only_unchanged_official_https_media_urls_are_accepted() {
    for bad in [
        "http://static.klipy.com/hello.gif",
        "https://external.example/hello.gif",
        "https://static.klipy.com.example/hello.gif",
        "https://api.klipy.com/hello.gif",
        "https://abc@static.klipy.com/hello.gif",
        "https://static.klipy.com:1234/hello.gif",
        "https://static.klipy.com/hello.gif#changed",
    ] {
        assert!(media_url(bad).is_none());
    }
    let url = "https://static.klipy.com/ii/12/1234/1.gif?v=1&b=9";
    assert_eq!(media_url(url).unwrap().as_str(), url);
}
