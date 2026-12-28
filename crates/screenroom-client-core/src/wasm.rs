use super::*;
use wasm_bindgen::prelude::*;

mod artwork;
pub(super) use artwork::fetch_artwork;

#[wasm_bindgen(typescript_custom_section)]
const DOMAIN_TYPES: &str = include_str!("wasm-models.ts");

#[wasm_bindgen(typescript_custom_section)]
const ERROR_TYPES: &str = "export interface ClientFailure extends Error { code: 'playback' | 'playback_uncertain' | 'invalid_argument' | 'not_found' | 'unavailable' | 'deadline_exceeded' | 'cancelled' | 'resource_exhausted' | 'rpc' | 'invalid_response'; grpc_code?: number; playback_code?: PlaybackErrorCode; }";

fn js_error(error: ClientError) -> JsValue {
    let value = js_sys::Error::new(&error.to_string());
    if let ClientError::Playback { code } = &error {
        if let Ok(code) = to_js(code) {
            let _ = js_sys::Reflect::set(&value, &"playback_code".into(), &code);
        }
    }
    if let ClientError::Rpc { code, .. } = &error {
        let _ = js_sys::Reflect::set(&value, &"grpc_code".into(), &JsValue::from(*code));
    }
    let code = match error {
        ClientError::Playback { .. } => "playback",
        ClientError::PlaybackUncertain => "playback_uncertain",
        ClientError::InvalidArgument { .. } => "invalid_argument",
        ClientError::NotFound { .. } => "not_found",
        ClientError::Unavailable { .. } => "unavailable",
        ClientError::DeadlineExceeded => "deadline_exceeded",
        ClientError::Cancelled => "cancelled",
        ClientError::ResourceExhausted { .. } => "resource_exhausted",
        ClientError::Rpc { .. } => "rpc",
        ClientError::InvalidResponse { .. } => "invalid_response",
    };
    let _ = js_sys::Reflect::set(&value, &"code".into(), &code.into());
    value.into()
}
fn from_js<T: DeserializeOwned>(value: JsValue) -> Result<T, JsValue> {
    serde_wasm_bindgen::from_value(value).map_err(|e| js_error(invalid(e.to_string())))
}
fn to_js<T: Serialize>(value: T) -> Result<JsValue, JsValue> {
    value
        .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .map_err(|e| {
            js_error(ClientError::InvalidResponse {
                reason: e.to_string(),
            })
        })
}

#[wasm_bindgen(js_name=Client)]
pub struct WasmClient {
    inner: Arc<Client>,
}

thread_local! {
    static TRACE_PARENT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn trace_parent() -> Option<String> {
    TRACE_PARENT.with(|slot| slot.borrow().clone())
}

pub(crate) async fn with_trace_parent<T>(
    value: Option<String>,
    future: impl Future<Output = T>,
) -> T {
    let value = value.filter(|value| {
        let bytes = value.as_bytes();
        bytes.len() == 55
            && bytes.starts_with(b"00-")
            && bytes[35] == b'-'
            && bytes[52] == b'-'
            && [&bytes[3..35], &bytes[36..52]].iter().all(|id| {
                id.iter()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
                    && id.iter().any(|b| *b != b'0')
            })
            && matches!(&bytes[53..], b"00" | b"01")
    });
    let mut future = std::pin::pin!(future);
    std::future::poll_fn(|cx| {
        struct Restore(Option<String>);
        impl Drop for Restore {
            fn drop(&mut self) {
                TRACE_PARENT.with(|slot| slot.replace(self.0.take()));
            }
        }
        let _restore = Restore(TRACE_PARENT.with(|slot| slot.replace(value.clone())));
        future.as_mut().poll(cx)
    })
    .await
}

#[wasm_bindgen(js_class=Client)]
impl WasmClient {
    #[wasm_bindgen(js_name = withSession)]
    pub fn with_session(&self, user_id: String, token: String) -> Result<WasmClient, JsValue> {
        Ok(Self {
            inner: self.inner.with_session(user_id, token).map_err(js_error)?,
        })
    }

    #[wasm_bindgen(js_name = signIn, unchecked_return_type = "SignInResult")]
    pub async fn sign_in(
        &self,
        #[wasm_bindgen(unchecked_param_type = "SignInAction")] action: JsValue,
        trace_parent: Option<String>,
    ) -> Result<JsValue, JsValue> {
        to_js(
            with_trace_parent(trace_parent, self.inner.clone().sign_in(from_js(action)?))
                .await
                .map_err(js_error)?,
        )
    }

    #[wasm_bindgen(unchecked_return_type = "AccountView")]
    pub async fn manage(
        &self,
        #[wasm_bindgen(unchecked_param_type = "AccountAction")] action: JsValue,
        trace_parent: Option<String>,
    ) -> Result<JsValue, JsValue> {
        to_js(
            with_trace_parent(trace_parent, self.inner.clone().manage(from_js(action)?))
                .await
                .map_err(js_error)?,
        )
    }

    #[wasm_bindgen(unchecked_return_type = "DeviceView")]
    pub async fn connect(
        &self,
        #[wasm_bindgen(unchecked_param_type = "DeviceAction")] action: JsValue,
        trace_parent: Option<String>,
    ) -> Result<JsValue, JsValue> {
        to_js(
            with_trace_parent(trace_parent, self.inner.clone().connect(from_js(action)?))
                .await
                .map_err(js_error)?,
        )
    }

    pub fn operator(&self) -> crate::operator_wasm::WasmOperatorClient {
        crate::operator_wasm::WasmOperatorClient::from_client(self.inner.clone())
    }

    #[wasm_bindgen(unchecked_return_type = "CreatePlaybackSessionResponse")]
    pub async fn create_playback_session(
        &self,
        #[wasm_bindgen(unchecked_param_type = "CreatePlaybackSessionRequest")] request: JsValue,
        trace_parent: Option<String>,
    ) -> Result<JsValue, JsValue> {
        to_js(
            with_trace_parent(
                trace_parent,
                self.inner
                    .clone()
                    .create_playback_session(from_js(request)?),
            )
            .await
            .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "GetPlaybackSessionResponse")]
    pub async fn get_playback_session(
        &self,
        #[wasm_bindgen(unchecked_param_type = "GetPlaybackSessionRequest")] request: JsValue,
    ) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .get_playback_session(from_js(request)?)
                .await
                .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "UpdatePlaybackSessionResponse")]
    pub async fn update_playback_session(
        &self,
        #[wasm_bindgen(unchecked_param_type = "UpdatePlaybackSessionRequest")] request: JsValue,
    ) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .update_playback_session(from_js(request)?)
                .await
                .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "ReportPlaybackEventResponse")]
    pub async fn report_playback_event(
        &self,
        #[wasm_bindgen(unchecked_param_type = "ReportPlaybackEventRequest")] request: JsValue,
    ) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .report_playback_event(from_js(request)?)
                .await
                .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "StopPlaybackSessionResponse")]
    pub async fn stop_playback_session(
        &self,
        #[wasm_bindgen(unchecked_param_type = "StopPlaybackSessionRequest")] request: JsValue,
    ) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .stop_playback_session(from_js(request)?)
                .await
                .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(constructor)]
    pub fn new(
        #[wasm_bindgen(unchecked_param_type = "ClientConfig")] config: JsValue,
    ) -> Result<WasmClient, JsValue> {
        Ok(Self {
            inner: Client::new(from_js(config)?).map_err(js_error)?,
        })
    }
    pub fn cancel_all(&self) {
        self.inner.cancel_all();
    }
    pub fn invalidate_reads(&self) {
        self.inner.invalidate_reads();
    }
    #[wasm_bindgen(unchecked_return_type = "JellyfinSourcePage")]
    pub async fn list_jellyfin_sources(
        &self,
        #[wasm_bindgen(unchecked_param_type = "Page")] page: JsValue,
    ) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .list_jellyfin_sources(from_js(page)?)
                .await
                .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "JellyfinProfilePage")]
    pub async fn list_jellyfin_profiles(
        &self,
        source_id: String,
        #[wasm_bindgen(unchecked_param_type = "Page")] page: JsValue,
    ) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .list_jellyfin_profiles(source_id, from_js(page)?)
                .await
                .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "JellyfinLink | null")]
    pub async fn get_jellyfin_link(&self, source_id: String) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .get_jellyfin_link(source_id)
                .await
                .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "JellyfinLink")]
    pub async fn set_jellyfin_link(
        &self,
        source_id: String,
        jellyfin_user_id: String,
    ) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .set_jellyfin_link(source_id, jellyfin_user_id)
                .await
                .map_err(js_error)?,
        )
    }
    pub async fn clear_jellyfin_link(&self, source_id: String) -> Result<String, JsValue> {
        self.inner
            .clone()
            .clear_jellyfin_link(source_id)
            .await
            .map_err(js_error)
    }
    #[wasm_bindgen(unchecked_return_type = "HomeRow[]")]
    pub async fn get_home(
        &self,
        #[wasm_bindgen(unchecked_param_type = "SourceLibraryScope")] scope: JsValue,
        trace_parent: Option<String>,
    ) -> Result<JsValue, JsValue> {
        to_js(
            with_trace_parent(trace_parent, self.inner.clone().get_home(from_js(scope)?))
                .await
                .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "LibraryPage")]
    pub async fn list_libraries(
        &self,
        source_id: String,
        #[wasm_bindgen(unchecked_param_type = "Page")] page: JsValue,
    ) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .list_libraries(source_id, from_js(page)?)
                .await
                .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "ItemPage")]
    pub async fn list_library_items(
        &self,
        #[wasm_bindgen(unchecked_param_type = "SourceLibraryScope")] scope: JsValue,
        #[wasm_bindgen(unchecked_param_type = "Page")] page: JsValue,
        trace_parent: Option<String>,
    ) -> Result<JsValue, JsValue> {
        to_js(
            with_trace_parent(
                trace_parent,
                self.inner
                    .clone()
                    .list_library_items(from_js(scope)?, from_js(page)?),
            )
            .await
            .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "Item")]
    pub async fn get_item(
        &self,
        id: String,
        #[wasm_bindgen(unchecked_param_type = "SourceLibraryScope")] scope: JsValue,
        trace_parent: Option<String>,
    ) -> Result<JsValue, JsValue> {
        to_js(
            with_trace_parent(
                trace_parent,
                self.inner.clone().get_item(id, from_js(scope)?),
            )
            .await
            .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "Item | null")]
    pub async fn next_episode(
        &self,
        id: String,
        #[wasm_bindgen(unchecked_param_type = "SourceLibraryScope")] scope: JsValue,
        trace_parent: Option<String>,
    ) -> Result<JsValue, JsValue> {
        to_js(
            with_trace_parent(
                trace_parent,
                self.inner.clone().next_episode(id, from_js(scope)?),
            )
            .await
            .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "WatchPlan")]
    pub async fn watch_plan(
        &self,
        id: String,
        #[wasm_bindgen(unchecked_param_type = "SourceLibraryScope")] scope: JsValue,
        trace_parent: Option<String>,
    ) -> Result<JsValue, JsValue> {
        to_js(
            with_trace_parent(
                trace_parent,
                self.inner.clone().watch_plan(id, from_js(scope)?),
            )
            .await
            .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "WatchResult")]
    pub async fn set_watched(
        &self,
        id: String,
        #[wasm_bindgen(unchecked_param_type = "SourceLibraryScope")] scope: JsValue,
        watched: bool,
        token: String,
        trace_parent: Option<String>,
    ) -> Result<JsValue, JsValue> {
        to_js(
            with_trace_parent(
                trace_parent,
                self.inner
                    .clone()
                    .set_watched(id, from_js(scope)?, watched, token),
            )
            .await
            .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "CatalogInfo")]
    pub async fn get_catalog_info(&self) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .get_catalog_info()
                .await
                .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "ItemPage")]
    pub async fn list_children(
        &self,
        parent_id: String,
        #[wasm_bindgen(unchecked_param_type = "Page")] page: JsValue,
        #[wasm_bindgen(unchecked_param_type = "SourceLibraryScope")] scope: JsValue,
        trace_parent: Option<String>,
    ) -> Result<JsValue, JsValue> {
        to_js(
            with_trace_parent(
                trace_parent,
                self.inner
                    .clone()
                    .list_children(parent_id, from_js(page)?, from_js(scope)?),
            )
            .await
            .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "CreditPage")]
    pub async fn list_credits(
        &self,
        item_id: String,
        #[wasm_bindgen(unchecked_param_type = "Page")] page: JsValue,
        #[wasm_bindgen(unchecked_param_type = "SourceLibraryScope")] scope: JsValue,
    ) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .list_credits(item_id, from_js(page)?, from_js(scope)?)
                .await
                .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "CreditPage")]
    pub async fn search_people(
        &self,
        query: String,
        #[wasm_bindgen(unchecked_param_type = "Page")] page: JsValue,
        #[wasm_bindgen(unchecked_param_type = "SourceLibraryScope")] scope: JsValue,
    ) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .search_people(query, from_js(page)?, from_js(scope)?)
                .await
                .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "ItemPage")]
    pub async fn list_person_titles(
        &self,
        person_id: String,
        query: String,
        #[wasm_bindgen(unchecked_param_type = "Page")] page: JsValue,
        #[wasm_bindgen(unchecked_param_type = "SourceLibraryScope")] scope: JsValue,
    ) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .list_person_titles(person_id, query, from_js(page)?, from_js(scope)?)
                .await
                .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "SearchPage")]
    pub async fn search(
        &self,
        #[wasm_bindgen(unchecked_param_type = "SearchRequest")] request: JsValue,
    ) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .search(from_js(request)?)
                .await
                .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "SearchCapabilities")]
    pub async fn get_search_capabilities(&self) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .get_search_capabilities()
                .await
                .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "User")]
    pub async fn get_current_user(&self) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .get_current_user()
                .await
                .map_err(js_error)?,
        )
    }
    #[wasm_bindgen(unchecked_return_type = "ArtworkPage")]
    pub async fn list_artwork(
        &self,
        #[wasm_bindgen(unchecked_param_type = "SourceLibraryScope")] scope: JsValue,
        #[wasm_bindgen(unchecked_param_type = "Page")] page: JsValue,
    ) -> Result<JsValue, JsValue> {
        to_js(
            self.inner
                .clone()
                .list_artwork(from_js(scope)?, from_js(page)?)
                .await
                .map_err(js_error)?,
        )
    }
    pub async fn load_artwork(&self, url: String) -> Result<Vec<u8>, JsValue> {
        self.inner.clone().load_artwork(url).await.map_err(js_error)
    }
}

#[wasm_bindgen(js_name = default_settings, unchecked_return_type = "ClientSettings")]
pub fn wasm_default_settings() -> Result<JsValue, JsValue> {
    to_js(default_settings())
}

#[wasm_bindgen(js_name = validate_settings, unchecked_return_type = "ClientSettings")]
pub fn wasm_validate_settings(
    #[wasm_bindgen(unchecked_param_type = "ClientSettings")] settings: JsValue,
) -> Result<JsValue, JsValue> {
    to_js(validate_settings(from_js(settings)?).map_err(js_error)?)
}

#[wasm_bindgen(js_name = normalize_saved_settings, unchecked_return_type = "ClientSettings")]
pub fn wasm_normalize_saved_settings(
    #[wasm_bindgen(unchecked_param_type = "ClientSettings")] settings: JsValue,
) -> Result<JsValue, JsValue> {
    to_js(normalize_saved_settings(from_js(settings)?).map_err(js_error)?)
}
