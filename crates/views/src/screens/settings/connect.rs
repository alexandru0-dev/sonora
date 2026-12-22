use gpui::prelude::*;
use gpui::{AnyElement, App, Context, PathPromptOptions, SharedString, div};
use i18n::t;
use state::{ConnectName, Outcome, Sonora, Toasts};
use ui::{ActiveTheme as _, Button, Field, Form, Label, MenuItem, Picker, Switch};

use super::Row;
use super::{Group, SettingsView, Slot};

const CONNECT_NAME: &str = "spotify-connect-name";

impl SettingsView {
    /// The device list group, left out while the signed-in provider has no device list: Spotify
    /// Connect, whose name rows only stand while the device is on, which it never is while
    /// Soloist plays, Jellyfin's remote control, named by the sign-in, or YouTube's Cast devices,
    /// which never list Sonora at all.
    pub(super) fn connect_groups(&self, cx: &App) -> Vec<Group> {
        if !Sonora::global(cx).devices.read(cx).supported() {
            return Vec::new();
        }
        if jellyfin(cx) {
            return vec![Group::new("settings-group-jellyfin-remote").rows([Slot::SpotifyConnect])];
        }
        if youtube(cx) {
            return vec![Group::new("settings-group-youtube-cast").rows([Slot::SpotifyConnect])];
        }
        if tidal(cx) {
            let settings = self.settings.read(cx);
            let mut slots = vec![Slot::SpotifyConnect];
            if settings.spotify_connect() {
                slots.push(Slot::SpotifyConnectName);
                if settings.spotify_connect_name() == ConnectName::Custom {
                    slots.push(Slot::SpotifyConnectCustom);
                }
                slots.push(Slot::TidalConnectCertificate);
            }
            return vec![Group::new("settings-group-tidal-connect").rows(slots)];
        }

        let settings = self.settings.read(cx);
        let mut slots = vec![Slot::SpotifyConnect];
        if settings.spotify_connect() && !self.soloist_plays(cx) {
            slots.push(Slot::SpotifyConnectName);
            if settings.spotify_connect_name() == ConnectName::Custom {
                slots.push(Slot::SpotifyConnectCustom);
            }
        }
        vec![Group::new("settings-group-spotify-connect").rows(slots)]
    }

    /// The switch that lists this app on the account's devices. Soloist is the account's
    /// device while it plays, so the switch is out of use then and shows off.
    pub(super) fn spotify_connect_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let unavailable = self.soloist_plays(cx);
        let on = self.settings.read(cx).spotify_connect();

        let label = match () {
            () if jellyfin(cx) => t!("settings-jellyfin-remote"),
            () if youtube(cx) => t!("settings-youtube-cast"),
            () if tidal(cx) => t!("settings-tidal-connect"),
            () => t!("settings-spotify-connect"),
        };
        Row::switch(
            label,
            Switch::new("spotify-connect", on && !unavailable)
                .disabled(unavailable)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_spotify_connect(!on, cx));
                })),
        )
        .taken_by_soloist(unavailable)
        .into_any_element()
    }

    pub(super) fn spotify_connect_name_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.settings.read(cx).spotify_connect_name();

        let picker = Picker::new(
            CONNECT_NAME,
            &self.popovers,
            i18n::lookup(chosen.key(), None),
        )
        .width(Picker::NARROW)
        .items(ConnectName::ALL.map(|name| {
            MenuItem::new(name.id(), i18n::lookup(name.key(), None))
                .selected(name == chosen)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.update(cx, |settings, cx| {
                        settings.set_spotify_connect_name(name, cx)
                    });
                    cx.notify();
                }))
        }));

        Row::picker(t!("settings-spotify-connect-name"), picker).into_any_element()
    }

    pub(super) fn spotify_connect_custom_row(&self, cx: &App) -> AnyElement {
        Row::new(
            t!("settings-spotify-connect-custom"),
            Form::new("settings-spotify-connect-form")
                .w(Picker::WIDE)
                .field(Field::new(&self.connect_name, cx)),
        )
        .into_any_element()
    }

    /// The TIDAL Connect device certificate PEM file picker row.
    pub(super) fn tidal_connect_certificate_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = *cx.theme();
        let name = self
            .settings
            .read(cx)
            .tidal_connect_certificate()
            .map(|path| match path.file_name() {
                Some(name) => SharedString::from(name.to_string_lossy().into_owned()),
                None => SharedString::from(path.to_string_lossy().into_owned()),
            });
        let label = match name {
            Some(_) => t!("settings-tidal-connect-certificate-change"),
            None => t!("settings-tidal-connect-certificate-choose"),
        };
        let choose = Button::new("tidal-connect-certificate-choose")
            .label(label)
            .small()
            .outline()
            .on_click(cx.listener(|this, _, _, cx| this.choose_tidal_certificate(cx)));

        let control = div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .when_some(name, |this, name| {
                this.child(
                    Label::new(name)
                        .spoken("settings-tidal-connect-certificate-name")
                        .min_w_0()
                        .max_w(theme.metrics.cover)
                        .truncate()
                        .text_color(theme.muted_foreground),
                )
                .child(
                    Button::new("tidal-connect-certificate-remove")
                        .ghost()
                        .small()
                        .icon("icons/x.svg")
                        .tint(theme.muted_foreground)
                        .tooltip("settings-tidal-connect-certificate-remove")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.tidal_cert_task = None;
                            this.settings.update(cx, |settings, cx| {
                                settings.set_tidal_connect_certificate(None, cx);
                            });
                            cx.notify();
                        })),
                )
            })
            .child(choose);

        Row::new(t!("settings-tidal-connect-certificate"), control).into_any_element()
    }

    fn choose_tidal_certificate(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        self.tidal_cert_task = Some(cx.spawn(async move |this, cx| {
            let path = match receiver.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Err(error)) => {
                    log::warn!("settings: cannot open the file dialog: {error:#}");
                    cx.update(|cx| Toasts::show(Outcome::Failed, "toast-file-dialog-failed", cx));
                    None
                }
                _ => None,
            };
            let Some(path) = path else {
                return;
            };
            this.update(cx, |this, cx| {
                this.settings.update(cx, |settings, cx| {
                    settings.set_tidal_connect_certificate(Some(path), cx);
                });
                cx.notify();
            })
            .ok();
        }));
    }
}

/// Whether the signed-in provider is Tidal, whose Connect receiver advertises Sonora over mDNS.
pub(super) fn tidal(cx: &App) -> bool {
    Sonora::global(cx).session.read(cx).provider_slug() == Some("tidal")
}

/// Whether the signed-in provider is Jellyfin, whose device list is its remote control and
/// takes its device name from the sign-in.
pub(super) fn jellyfin(cx: &App) -> bool {
    Sonora::global(cx)
        .session
        .read(cx)
        .provider_slug()
        .is_some_and(|slug| music::credentials::kind(slug) == "jellyfin")
}

/// Whether the signed-in provider is YouTube, whose device list is the Cast devices on the
/// network that playback can be handed to.
pub(super) fn youtube(cx: &App) -> bool {
    Sonora::global(cx).session.read(cx).provider_slug() == Some("youtube")
}
