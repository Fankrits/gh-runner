//! What the wizard offers, against a mocked GitHub API.

use gh_runner::{
    commands::wizard,
    github::{GitHubClient, auth::Token},
};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path, query_param},
};

fn repository(name: &str, private: bool, admin: bool, archived: bool) -> serde_json::Value {
    serde_json::json!({
        "full_name": name,
        "private": private,
        "archived": archived,
        "permissions": {"admin": admin},
    })
}

async fn mount(server: &MockServer, route: &str, page: &str, body: Vec<serde_json::Value>) {
    Mock::given(method("GET"))
        .and(path(route))
        .and(query_param("page", page))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

fn client(server: &MockServer) -> GitHubClient {
    GitHubClient::new(server.uri(), Token::new("token")).unwrap()
}

#[tokio::test]
async fn offers_only_repositories_that_can_take_runners() {
    let server = MockServer::start().await;
    // A full first page forces a second request.
    let first = (0..100)
        .map(|i| repository(&format!("me/read-only-{i}"), true, false, false))
        .collect();
    mount(&server, "/user/repos", "1", first).await;
    let second = vec![
        repository("me/private", true, true, false),
        repository("me/public", false, true, false),
        repository("me/archived", true, true, true),
    ];
    mount(&server, "/user/repos", "2", second).await;
    let client = client(&server);

    let safe = wizard::repositories(&client, false).await.unwrap();
    assert_eq!(safe, ["me/private"]);
    let all = wizard::repositories(&client, true).await.unwrap();
    assert_eq!(all, ["me/private", "me/public"]);
}

#[tokio::test]
async fn offers_only_organizations_the_user_owns() {
    let server = MockServer::start().await;
    let membership = |login: &str, role: &str| serde_json::json!({"role": role, "organization": {"login": login}});
    let body = vec![membership("mine", "admin"), membership("theirs", "member")];
    mount(&server, "/user/memberships/orgs", "1", body).await;

    let organizations = client(&server).admin_organizations().await.unwrap();

    assert_eq!(organizations, ["mine"]);
}
