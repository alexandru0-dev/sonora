use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, Focusable as _, IntoElement, RenderOnce, Window, div,
    prelude::*,
};
use i18n::t;
use music::{ConnectionAuth, ServerAuth, SignIn};
use ui::{Button, Field, Form, Input, Modal, TabBar};

type Action = Rc<dyn Fn(&(), &mut Window, &mut App)>;

/// Which authentication method the Subsonic sign-in form is currently showing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum AuthMode {
    #[default]
    Password,
    ApiKey,
}

/// The fields of a sign-in to a server of the user's own: its address, the account credentials
/// (username and password, or an OpenSubsonic API key) and the name the user gives the
/// connection. The screen that offers the sign-in keeps them, so what is typed survives a redraw.
#[derive(Clone)]
pub(crate) struct Credentials {
    server: Entity<Input>,
    username: Entity<Input>,
    password: Entity<Input>,
    api_key: Entity<Input>,
    name: Entity<Input>,
    auth_mode: Entity<AuthMode>,
}

impl Credentials {
    pub(crate) fn new<V: 'static>(cx: &mut Context<V>) -> Self {
        let auth_mode = cx.new(|_| AuthMode::Password);
        cx.observe(&auth_mode, |_, _, cx| cx.notify()).detach();
        let fields = Self {
            server: cx.new(|cx| Input::new("login-server-hint", cx).name("common-server-address")),
            username: cx.new(|cx| Input::new("", cx).name("login-username-hint")),
            password: cx.new(|cx| Input::new("", cx).name("login-password-hint").masked()),
            api_key: cx.new(|cx| Input::new("", cx).name("common-api-key").masked()),
            name: cx.new(|cx| {
                Input::new("login-connection-name-hint", cx).name("login-connection-name")
            }),
            auth_mode,
        };
        // a field marked as missing loses the mark as soon as something is typed into it
        for field in fields.all() {
            cx.observe(field, |_, field, cx| {
                if !field.read(cx).text().trim().is_empty() {
                    field.update(cx, |input, cx| input.set_invalid(false, cx));
                }
            })
            .detach();
        }
        fields
    }

    fn all(&self) -> [&Entity<Input>; 5] {
        [
            &self.server,
            &self.username,
            &self.password,
            &self.api_key,
            &self.name,
        ]
    }

    /// Fills the fields from a stored sign-in for editing it, leaving the password or API key
    /// empty so the stored one stays unless the user types another.
    pub(crate) fn fill(&self, connection: &music::Connection, cx: &mut App) {
        self.clear(cx);
        let name = connection.name.clone().unwrap_or_default();
        self.server
            .update(cx, |input, cx| input.set_text(&connection.server, cx));
        self.name.update(cx, |input, cx| input.set_text(&name, cx));
        let mode = match &connection.auth {
            ConnectionAuth::Password { username } => {
                self.username
                    .update(cx, |input, cx| input.set_text(username, cx));
                AuthMode::Password
            }
            ConnectionAuth::ApiKey => AuthMode::ApiKey,
        };
        self.auth_mode.update(cx, |current, cx| {
            *current = mode;
            cx.notify();
        });
    }

    /// Empties every field and clears the missing marks.
    pub(crate) fn clear(&self, cx: &mut App) {
        for field in self.all() {
            field.update(cx, |input, cx| {
                input.set_text("", cx);
                input.set_invalid(false, cx);
            });
        }
        self.auth_mode.update(cx, |current, cx| {
            *current = AuthMode::Password;
            cx.notify();
        });
    }

    /// The sign-in typed for the account `slug`, or `None` while a field it needs is missing.
    /// A Jellyfin account may have no password, and leaving out both the username and the
    /// password of a new Jellyfin sign-in asks for Quick Connect. A Subsonic account may sign in
    /// with an OpenSubsonic API key instead of a username and password. An edit of a stored
    /// sign-in (`editing`) may leave the password or API key empty to keep the stored one.
    pub(crate) fn filled(&self, slug: &str, editing: bool, cx: &App) -> Option<SignIn> {
        let server = self.server.read(cx).text().to_string();
        let name = self.name.read(cx).text().trim().to_string();
        let name = (!name.is_empty()).then_some(name);
        let jellyfin = music::credentials::kind(slug) == "jellyfin";
        let mode = match jellyfin {
            true => AuthMode::Password,
            false => *self.auth_mode.read(cx),
        };
        match mode {
            AuthMode::ApiKey => {
                let api_key = self.api_key.read(cx).text().to_string();
                let missing = server.trim().is_empty() || (api_key.trim().is_empty() && !editing);
                (!missing).then(|| SignIn::Credentials {
                    server,
                    auth: ServerAuth::ApiKey(api_key),
                    name,
                })
            }
            AuthMode::Password => {
                let username = self.username.read(cx).text().to_string();
                let password = self.password.read(cx).text().to_string();
                let quick_connect =
                    jellyfin && !editing && username.trim().is_empty() && password.is_empty();
                let missing = server.trim().is_empty()
                    || (username.trim().is_empty() && !quick_connect)
                    || (password.is_empty() && !jellyfin && !editing);
                (!missing).then(|| SignIn::Credentials {
                    server,
                    auth: ServerAuth::Password { username, password },
                    name,
                })
            }
        }
    }

    /// Marks every field in `needed` that is still empty and moves the focus to the first of
    /// them. Returns whether all of them hold something.
    fn check(&self, needed: &[&Entity<Input>], window: &mut Window, cx: &mut App) -> bool {
        let empty: Vec<&Entity<Input>> = needed
            .iter()
            .copied()
            .filter(|field| field.read(cx).text().trim().is_empty())
            .collect();
        for field in &empty {
            field.update(cx, |input, cx| input.set_invalid(true, cx));
        }
        if let Some(first) = empty.first() {
            let focus = first.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        }
        empty.is_empty()
    }
}

/// The dialog that asks for a server's address, the account on it and a name for the
/// connection. A new Jellyfin sign-in also offers Quick Connect, which needs only the address.
/// The same dialog edits a stored sign-in.
#[derive(IntoElement)]
pub(crate) struct CredentialsPrompt {
    fields: Credentials,
    provider: &'static str,
    editing: bool,
    submit: Option<Action>,
    cancel: Option<Action>,
}

impl CredentialsPrompt {
    pub(crate) fn new(fields: &Credentials) -> Self {
        Self {
            fields: fields.clone(),
            provider: "subsonic",
            editing: false,
            submit: None,
            cancel: None,
        }
    }

    /// Names the provider signing in, whose title and explanation the dialog shows.
    /// Subsonic's is the default.
    pub(crate) fn provider(mut self, slug: &'static str) -> Self {
        self.provider = slug;
        self
    }

    /// Edits a stored sign-in instead of making a new one, so the password may stay empty to
    /// keep the stored one and the button saves rather than signs in.
    pub(crate) fn editing(mut self, editing: bool) -> Self {
        self.editing = editing;
        self
    }

    pub(crate) fn on_submit(
        mut self,
        handler: impl Fn(&(), &mut Window, &mut App) + 'static,
    ) -> Self {
        self.submit = Some(Rc::new(handler));
        self
    }

    pub(crate) fn on_cancel(
        mut self,
        handler: impl Fn(&(), &mut Window, &mut App) + 'static,
    ) -> Self {
        self.cancel = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for CredentialsPrompt {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            fields,
            provider,
            editing,
            submit,
            cancel,
        } = self;
        let jellyfin = music::credentials::kind(provider) == "jellyfin";
        let mode = match jellyfin {
            true => AuthMode::Password,
            false => *fields.auth_mode.read(cx),
        };
        let (title, detail) = match (editing, jellyfin) {
            (true, _) => (t!("login-server-edit-title"), None),
            (false, true) => (
                t!("login-jellyfin-title"),
                Some(t!("login-jellyfin-detail")),
            ),
            (false, false) => (t!("login-server-title"), Some(t!("login-server-detail"))),
        };
        let submit_label = match editing {
            true => t!("common-save"),
            false => t!("login-server-submit"),
        };
        // the sign-in itself, which needs the password everywhere but on Jellyfin or when
        // authenticating a Subsonic server with an API key. On a new Jellyfin sign-in empty
        // account fields ask for Quick Connect, which keeps it in reach of Enter.
        let sign_in: Action = {
            let fields = fields.clone();
            let submit = submit.clone();
            Rc::new(move |_, window, cx| {
                let blank = |field: &Entity<Input>| field.read(cx).text().is_empty();
                let mode = match jellyfin {
                    true => AuthMode::Password,
                    false => *fields.auth_mode.read(cx),
                };
                let quick =
                    jellyfin && !editing && blank(&fields.username) && blank(&fields.password);
                let needed = match (mode, jellyfin, quick, editing) {
                    (AuthMode::ApiKey, _, _, true) => vec![&fields.server],
                    (AuthMode::ApiKey, _, _, false) => vec![&fields.server, &fields.api_key],
                    (AuthMode::Password, true, true, _) => vec![&fields.server],
                    (AuthMode::Password, true, false, _) | (AuthMode::Password, false, _, true) => {
                        vec![&fields.server, &fields.username]
                    }
                    (AuthMode::Password, false, _, false) => {
                        vec![&fields.server, &fields.username, &fields.password]
                    }
                };
                if !fields.check(&needed, window, cx) {
                    return;
                }
                if let Some(submit) = &submit {
                    submit(&(), window, cx);
                }
            })
        };
        // Quick Connect needs only the address, and empty account fields are what ask for it
        let quick_connect = {
            let fields = fields.clone();
            let submit = submit.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                if !fields.check(&[&fields.server], window, cx) {
                    return;
                }
                for field in [&fields.username, &fields.password] {
                    field.update(cx, |input, cx| {
                        input.set_text("", cx);
                        input.set_invalid(false, cx);
                    });
                }
                if let Some(submit) = &submit {
                    submit(&(), window, cx);
                }
            }
        };
        let dismiss = move |_: &(), window: &mut Window, cx: &mut App| {
            if let Some(cancel) = &cancel {
                cancel(&(), window, cx);
            }
        };
        let (submitted, clicked) = (sign_in.clone(), sign_in);

        let auth_tabs = (!jellyfin).then(|| {
            let tab = |id: &'static str, label: gpui::SharedString, choice: AuthMode| {
                let fields = fields.clone();
                Button::new(id)
                    .small()
                    .ghost()
                    .flex_1()
                    .label(label)
                    .selected(mode == choice)
                    .on_click(move |_, _, cx| {
                        fields.auth_mode.update(cx, |current, cx| {
                            if *current != choice {
                                *current = choice;
                                cx.notify();
                            }
                        });
                        for field in [&fields.username, &fields.password, &fields.api_key] {
                            field.update(cx, |input, cx| input.set_invalid(false, cx));
                        }
                    })
            };
            TabBar::new("server-auth-method")
                .name(t!("login-auth-method"))
                .w_full()
                .items([
                    tab(
                        "server-auth-password",
                        t!("login-auth-password"),
                        AuthMode::Password,
                    ),
                    tab(
                        "server-auth-api-key",
                        t!("common-api-key"),
                        AuthMode::ApiKey,
                    ),
                ])
        });
        let form = Form::new("server-form")
            .field(
                Field::new(&fields.server, cx)
                    .label(t!("common-server-address"))
                    .required(true),
            )
            .map(|form| match mode {
                AuthMode::ApiKey => form.field(
                    Field::new(&fields.api_key, cx)
                        .label(t!("common-api-key"))
                        .required(!editing)
                        .when(editing, |field| field.note(t!("login-api-key-keep"))),
                ),
                AuthMode::Password => form
                    .field(
                        Field::new(&fields.username, cx)
                            .label(t!("login-username-hint"))
                            .required(!jellyfin || editing),
                    )
                    .field(
                        Field::new(&fields.password, cx)
                            .label(t!("login-password-hint"))
                            .required(!jellyfin && !editing)
                            .when(editing, |field| field.note(t!("login-password-keep"))),
                    ),
            })
            .field(Field::new(&fields.name, cx).label(t!("login-connection-name")))
            .on_submit(move |_, window, cx| submitted(&(), window, cx))
            .on_dismiss(dismiss.clone());

        Modal::new("server-prompt", title)
            .when_some(detail, |modal, detail| modal.detail(detail))
            .close_button()
            .when_some(auth_tabs, |modal, tabs| modal.child(tabs))
            .child(form)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .pt_2()
                    .child(
                        Button::new("submit-server")
                            .primary()
                            .large()
                            .w_full()
                            .label(submit_label)
                            .on_click(move |_, window, cx| clicked(&(), window, cx)),
                    )
                    .when(jellyfin && !editing, |this| {
                        this.child(
                            Button::new("quick-connect")
                                .outline()
                                .large()
                                .w_full()
                                .label(t!("login-quick-connect"))
                                .on_click(quick_connect),
                        )
                    }),
            )
            .on_dismiss(dismiss)
    }
}
