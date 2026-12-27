//! Manual, offline reference lookup. This module has no diagnostic session or adapter access.
use super::{DtcLookupStatus, PreviewWindow, RuntimePaths, UiLanguage};
use obdium::dtc_reference::{CatalogError, DtcCatalog, DtcKey, Reference, RESOURCE_SHA256};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::io;
use std::rc::Rc;
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

// A slow storage device must not block the window or accumulate further readers.
const LOAD_LIMIT: Duration = Duration::from_secs(5);

struct Pending {
    started: Instant,
    key: Option<DtcKey>,
    result: Receiver<Result<DtcCatalog, CatalogError>>,
}

#[derive(Default)]
pub(super) struct Lookup {
    catalog: Option<DtcCatalog>,
    pending: Option<Pending>,
}

#[derive(Debug)]
struct Reply {
    status: DtcLookupStatus,
    code: Option<DtcKey>,
    description: String,
}

impl Reply {
    fn new(status: DtcLookupStatus, code: Option<DtcKey>) -> Self {
        Self {
            status,
            code,
            description: String::new(),
        }
    }

    fn from_catalog(catalog: &DtcCatalog, key: DtcKey) -> Self {
        match catalog.lookup(&key) {
            Reference::English(text) => Self {
                status: DtcLookupStatus::Found,
                code: Some(key),
                description: text.to_owned(),
            },
            Reference::RequiresContext => Self::new(DtcLookupStatus::Context, Some(key)),
            Reference::Missing => Self::new(DtcLookupStatus::Missing, Some(key)),
        }
    }

    fn render(self, ui: &PreviewWindow) {
        ui.set_dtc_reference_description(self.description.into());
        ui.set_dtc_reference_code(
            self.code
                .as_ref()
                .map(DtcKey::as_str)
                .unwrap_or_default()
                .into(),
        );
        ui.set_dtc_lookup_status(self.status);
    }
}

impl Lookup {
    fn edit(&mut self, text: &str) -> Reply {
        if let Some(pending) = &mut self.pending {
            pending.key = None;
        }
        let status = if text.len() <= 5 {
            DtcLookupStatus::Idle
        } else {
            DtcLookupStatus::Invalid
        };
        Reply::new(status, None)
    }

    fn search(&mut self, paths: &RuntimePaths, text: &str, now: Instant) -> Reply {
        // A new request also supersedes a pending one when invoked without an edit event.
        if let Some(pending) = &mut self.pending {
            pending.key = None;
        }
        let Some(key) = DtcKey::parse(text) else {
            return Reply::new(DtcLookupStatus::Invalid, None);
        };
        if key.requires_context() {
            return Reply::new(DtcLookupStatus::Context, Some(key));
        }
        if let Some(catalog) = &self.catalog {
            return Reply::from_catalog(catalog, key);
        }
        if let Some(pending) = &mut self.pending {
            if now.saturating_duration_since(pending.started) >= LOAD_LIMIT {
                return Reply::new(DtcLookupStatus::Expired, Some(key));
            }
            pending.key = Some(key.clone());
        } else {
            let paths = paths.clone();
            let (send, result) = sync_channel(1);
            if std::thread::Builder::new()
                .name("dtc-reference".into())
                .spawn(move || {
                    let _ = send.send(DtcCatalog::load(&paths));
                })
                .is_err()
            {
                return Reply::new(DtcLookupStatus::Unavailable, Some(key));
            }
            self.pending = Some(Pending {
                started: now,
                key: Some(key.clone()),
                result,
            });
        }
        Reply::new(DtcLookupStatus::Loading, Some(key))
    }

    fn poll(&mut self, now: Instant) -> Option<Reply> {
        let pending = self.pending.as_mut()?;
        if now.saturating_duration_since(pending.started) >= LOAD_LIMIT {
            if let Some(key) = pending.key.take() {
                return Some(Reply::new(DtcLookupStatus::Expired, Some(key)));
            }
        }
        let result = match pending.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err(CatalogError::Unavailable),
            Err(TryRecvError::Empty) => return None,
        };
        let request = self.pending.take()?.key;
        let reply = match result {
            Ok(catalog) => {
                self.catalog = Some(catalog);
                Reply::from_catalog(self.catalog.as_ref()?, request?)
            }
            Err(error) => {
                let status = match error {
                    CatalogError::Unavailable => DtcLookupStatus::Unavailable,
                    CatalogError::Unverified => DtcLookupStatus::Unverified,
                };
                Reply::new(status, Some(request?))
            }
        };
        Some(reply)
    }

    pub(super) fn refresh(&mut self, ui: &PreviewWindow, now: Instant) {
        if let Some(reply) = self.poll(now) {
            if reply.code == DtcKey::parse(&ui.get_dtc_search_input()) {
                reply.render(ui);
            }
        }
    }
}

pub(super) fn configure(ui: &PreviewWindow, paths: RuntimePaths) -> Rc<RefCell<Lookup>> {
    let lookup = Rc::new(RefCell::new(Lookup::default()));
    ui.set_dtc_reference_revision(RESOURCE_SHA256.chars().take(12).collect::<String>().into());
    let weak = ui.as_weak();
    let state = Rc::clone(&lookup);
    ui.on_edit_dtc_search(move |value| {
        if let Some(ui) = weak.upgrade() {
            let reply = state.borrow_mut().edit(&value);
            if value.len() > 5 {
                ui.set_dtc_search_input(Default::default());
            }
            reply.render(&ui);
        }
    });
    let weak = ui.as_weak();
    let state = Rc::clone(&lookup);
    ui.on_find_dtc(move || {
        if let Some(ui) = weak.upgrade() {
            let reply =
                state
                    .borrow_mut()
                    .search(&paths, &ui.get_dtc_search_input(), Instant::now());
            reply.render(&ui);
        }
    });
    lookup
}

pub(super) fn verify_window(
    ui: &PreviewWindow,
    language: UiLanguage,
    lookup: &RefCell<Lookup>,
    paths: &RuntimePaths,
) -> io::Result<()> {
    let (source, context) = match language {
        UiLanguage::English => (
            "Local reference in English",
            "Vehicle-specific information is required",
        ),
        UiLanguage::PortuguesePortugal => (
            "Referência local em inglês",
            "São necessários dados específicos do veículo",
        ),
    };
    if lookup.borrow().catalog.is_none() {
        // Only the explicit smoke path primes the cache before exercising the window callbacks.
        lookup.borrow_mut().catalog = Some(DtcCatalog::load(paths).map_err(io::Error::other)?);
    }
    for (input, status, marker) in [
        ("p0300", DtcLookupStatus::Found, source),
        ("P0201", DtcLookupStatus::Found, source),
        ("P0212", DtcLookupStatus::Found, source),
        ("P0309", DtcLookupStatus::Found, source),
        ("p0310", DtcLookupStatus::Found, source),
        ("P0312", DtcLookupStatus::Found, source),
        ("P0102", DtcLookupStatus::Found, source),
        ("P0103", DtcLookupStatus::Found, source),
        ("P0130", DtcLookupStatus::Found, source),
        ("P0133", DtcLookupStatus::Found, source),
        ("P0135", DtcLookupStatus::Found, source),
        ("P0150", DtcLookupStatus::Found, source),
        ("P0161", DtcLookupStatus::Found, source),
        ("P0420", DtcLookupStatus::Found, source),
        ("P0430", DtcLookupStatus::Found, source),
        ("P0443", DtcLookupStatus::Found, source),
        ("P0446", DtcLookupStatus::Found, source),
        ("P0447", DtcLookupStatus::Found, source),
        ("P0410", DtcLookupStatus::Found, source),
        ("P0411", DtcLookupStatus::Found, source),
        ("P0412", DtcLookupStatus::Found, source),
        ("P0413", DtcLookupStatus::Found, source),
        ("P0414", DtcLookupStatus::Found, source),
        ("P0415", DtcLookupStatus::Found, source),
        ("P0416", DtcLookupStatus::Found, source),
        ("P0417", DtcLookupStatus::Found, source),
        ("P0418", DtcLookupStatus::Found, source),
        ("P0419", DtcLookupStatus::Found, source),
        ("P0491", DtcLookupStatus::Found, source),
        ("P0492", DtcLookupStatus::Found, source),
        ("P2257", DtcLookupStatus::Found, source),
        ("P2258", DtcLookupStatus::Found, source),
        ("P2259", DtcLookupStatus::Found, source),
        ("P2260", DtcLookupStatus::Found, source),
        ("P2430", DtcLookupStatus::Found, source),
        ("P2431", DtcLookupStatus::Found, source),
        ("P2432", DtcLookupStatus::Found, source),
        ("P2433", DtcLookupStatus::Found, source),
        ("P2434", DtcLookupStatus::Found, source),
        ("P2435", DtcLookupStatus::Found, source),
        ("P2436", DtcLookupStatus::Found, source),
        ("P2437", DtcLookupStatus::Found, source),
        ("P2438", DtcLookupStatus::Found, source),
        ("P2439", DtcLookupStatus::Found, source),
        ("P2440", DtcLookupStatus::Found, source),
        ("P2441", DtcLookupStatus::Found, source),
        ("P2442", DtcLookupStatus::Found, source),
        ("P2443", DtcLookupStatus::Found, source),
        ("P2444", DtcLookupStatus::Found, source),
        ("P2445", DtcLookupStatus::Found, source),
        ("P2446", DtcLookupStatus::Found, source),
        ("P2447", DtcLookupStatus::Found, source),
        ("P0313", DtcLookupStatus::Found, source),
        ("P1000", DtcLookupStatus::Context, context),
        ("P0FFF", DtcLookupStatus::Missing, "P0FFF"),
        ("P0000", DtcLookupStatus::Invalid, "P0300"),
    ] {
        ui.set_dtc_search_input(input.into());
        ui.invoke_edit_dtc_search(input.into());
        if !ui.get_dtc_reference_text().is_empty() || !ui.get_dtc_reference_description().is_empty()
        {
            return Err(io::Error::other("Stale DTC reference after editing"));
        }
        ui.invoke_find_dtc();
        let text = ui.get_dtc_reference_text();
        let expected = match input {
            "p0300" => "Falhas de combustão aleatórias ou em vários cilindros",
            "P0201" => "Circuito do injetor do cilindro 1",
            "P0212" => "Circuito do injetor do cilindro 12",
            "P0309" => "Falha de combustão no cilindro 9",
            "p0310" => "Falha de combustão no cilindro 10",
            "P0312" => "Falha de combustão no cilindro 12",
            "P0102" => "Circuito do medidor de caudal de ar · Sinal baixo",
            "P0103" => "Circuito do medidor de caudal de ar · Sinal alto",
            "P0130" => "Circuito do sensor de oxigénio · banco 1 · sensor 1",
            "P0133" => "Circuito do sensor de oxigénio · banco 1 · sensor 1 · Resposta lenta",
            "P0135" => {
                "Circuito do sensor de oxigénio · banco 1 · sensor 1 · Circuito do aquecedor"
            }
            "P0150" => "Circuito do sensor de oxigénio · banco 2 · sensor 1",
            "P0161" => {
                "Circuito do sensor de oxigénio · banco 2 · sensor 2 · Circuito do aquecedor"
            }
            "P0420" | "P0430" => {
                "A referência indica eficiência do sistema catalítico abaixo do limiar no banco indicado; não identifica a causa nem confirma uma avaria no catalisador"
            }
            "P0443" => {
                "Circuito de controlo da válvula de purga do sistema de emissões por evaporação"
            }
            "P0446" => "Circuito de controlo da ventilação do sistema de emissões por evaporação",
            "P0447" => {
                "Indicação de circuito aberto no controlo da ventilação do sistema de emissões por evaporação"
            }
            "P0410" => {
                "A referência identifica o sistema de ar secundário; não determina a causa nem confirma uma peça avariada"
            }
            "P0411" => {
                "A indicação de fluxo no sistema de ar secundário não determina a origem nem confirma uma peça avariada"
            }
            "P0412" | "P0413" | "P0414" | "P0415" | "P0416" | "P0417" => {
                "A referência aponta para o circuito da válvula de comutação do sistema de ar secundário; não confirma que a válvula esteja avariada"
            }
            "P0418" | "P0419" => {
                "O circuito de controlo pertence ao sistema de ar secundário; o código, por si só, não identifica a causa"
            }
            "P0491" | "P0492" => {
                "A indicação de fluxo insuficiente não determina a causa nem confirma uma peça avariada"
            }
            "P2257" | "P2258" | "P2259" | "P2260" => {
                "O nível de sinal indicado refere-se ao circuito de controlo do sistema de ar secundário; não determina, por si só, uma avaria"
            }
            "P2430" | "P2435" => {
                "A referência aponta para o circuito de fluxo/pressão do sistema de ar secundário; não identifica a origem do sinal"
            }
            "P2431" | "P2436" => {
                "A indicação de gama/desempenho não confirma um sensor avariado nem identifica a causa"
            }
            "P2432" | "P2437" => {
                "A indicação de nível baixo não determina, por si só, a causa nem confirma uma peça avariada"
            }
            "P2433" | "P2438" => {
                "A indicação de nível alto não determina, por si só, a causa nem confirma uma peça avariada"
            }
            "P2434" | "P2439" => {
                "A indicação intermitente não prova uma falha contínua nem identifica a origem do sinal"
            }
            "P2440" | "P2442" => {
                "O código indica a válvula em estado aberto, mas não prova um bloqueio mecânico nem identifica a causa"
            }
            "P2441" | "P2443" => {
                "O código indica a válvula em estado fechado, mas não prova um bloqueio mecânico nem identifica a causa"
            }
            "P2444" | "P2446" => {
                "O código indica a bomba em funcionamento, mas não confirma uma peça avariada nem determina a causa"
            }
            "P2445" | "P2447" => {
                "O código indica a bomba sem funcionamento, mas não confirma uma peça avariada nem determina a causa"
            }
            _ => "",
        };
        let translated = language == UiLanguage::PortuguesePortugal && !expected.is_empty();
        if text.starts_with("Nota técnica · ") != translated
            || (translated && !text.contains(expected))
        {
            return Err(io::Error::other(format!(
                "DTC technical note mismatch for {input}"
            )));
        }
        if ui.get_dtc_lookup_status() != status
            || !text.contains(marker)
            || (status == DtcLookupStatus::Found) == ui.get_dtc_reference_description().is_empty()
        {
            return Err(io::Error::other(
                "DTC reference status, catalogue or localisation mismatch",
            ));
        }
    }
    ui.set_dtc_search_input("P0300P0301".into());
    ui.invoke_edit_dtc_search(ui.get_dtc_search_input());
    if !ui.get_dtc_search_input().is_empty()
        || ui.get_dtc_lookup_status() != DtcLookupStatus::Invalid
    {
        return Err(io::Error::other(
            "An oversized search was retained or accepted",
        ));
    }
    ui.invoke_edit_dtc_search(Default::default());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::mpsc::SyncSender;

    fn paths() -> RuntimePaths {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        RuntimePaths::new(
            root.join("../../backend/data"),
            root.join("target/reference-test"),
        )
        .unwrap()
    }

    fn queued(started: Instant) -> (Lookup, SyncSender<Result<DtcCatalog, CatalogError>>) {
        let (send, result) = sync_channel(1);
        let pending = Pending {
            started,
            key: DtcKey::parse("P0300"),
            result,
        };
        (
            Lookup {
                catalog: None,
                pending: Some(pending),
            },
            send,
        )
    }

    #[test]
    fn editing_cancels_the_result_but_keeps_the_loaded_index() {
        let now = Instant::now();
        let paths = paths();
        let (mut lookup, send) = queued(now);
        assert!(lookup.poll(now).is_none());
        assert_eq!(lookup.edit("P03").status, DtcLookupStatus::Idle);
        send.send(DtcCatalog::load(&paths)).unwrap();
        assert!(lookup.poll(now).is_none());
        assert!(lookup.pending.is_none());
        let reply = lookup.search(&paths, "P0300", now);
        assert_eq!(reply.status, DtcLookupStatus::Found);
        assert!(!reply.description.is_empty());
        assert_eq!(reply.code, DtcKey::parse("P0300"));
        let missing = lookup.search(&paths, "P0FFF", now);
        assert_eq!(missing.status, DtcLookupStatus::Missing);
        assert!(missing.description.is_empty());
    }

    #[test]
    fn new_explicit_query_reuses_one_load_and_expiry_cannot_publish_late_data() {
        let now = Instant::now();
        let paths = paths();
        let (mut lookup, send) = queued(now);
        lookup.edit("P07");
        assert_eq!(
            lookup.search(&paths, "U0100", now).status,
            DtcLookupStatus::Loading
        );
        send.send(DtcCatalog::load(&paths)).unwrap();
        let reply = lookup.poll(now).unwrap();
        assert_eq!(reply.code, DtcKey::parse("U0100"));
        assert_eq!(reply.status, DtcLookupStatus::Found);
        let (mut lookup, send) = queued(now);
        assert_eq!(
            lookup.poll(now + LOAD_LIMIT).unwrap().status,
            DtcLookupStatus::Expired
        );
        assert_eq!(
            lookup.search(&paths, "P0300", now + LOAD_LIMIT).status,
            DtcLookupStatus::Expired
        );
        send.send(DtcCatalog::load(&paths)).unwrap();
        assert!(lookup.poll(now + LOAD_LIMIT).is_none());
        assert!(lookup.pending.is_none());
    }

    #[test]
    fn invalid_and_contextual_queries_never_open_the_catalogue() {
        let now = Instant::now();
        let paths = paths();
        let mut lookup = Lookup::default();
        for (text, expected) in [
            ("P0000", DtcLookupStatus::Invalid),
            ("P0300\n", DtcLookupStatus::Invalid),
            ("P1000", DtcLookupStatus::Context),
            ("B1000", DtcLookupStatus::Context),
        ] {
            let reply = lookup.search(&paths, text, now);
            assert_eq!(reply.status, expected);
            assert!(reply.description.is_empty());
            assert!(lookup.pending.is_none() && lookup.catalog.is_none());
        }
    }

    #[test]
    fn unavailable_or_modified_resources_never_become_missing_codes() {
        let now = Instant::now();
        for (error, status) in [
            (CatalogError::Unavailable, DtcLookupStatus::Unavailable),
            (CatalogError::Unverified, DtcLookupStatus::Unverified),
        ] {
            let (mut lookup, send) = queued(now);
            send.send(Err(error)).unwrap();
            let reply = lookup.poll(now).unwrap();
            assert_eq!(reply.status, status);
            assert!(reply.description.is_empty());
            assert!(lookup.pending.is_none() && lookup.catalog.is_none());
        }
        let (mut lookup, send) = queued(now);
        drop(send);
        assert_eq!(
            lookup.poll(now).unwrap().status,
            DtcLookupStatus::Unavailable
        );
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn only_reviewed_reference_keys_gain_a_portuguese_note() {
        let ui = crate::core_boundary_tests::headless_window();
        crate::apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
        let catalog = DtcCatalog::load(&paths()).unwrap();
        let mut notes = 0;
        for raw in 1..=0xFFF {
            let code = format!("P0{raw:03X}");
            let key = DtcKey::parse(&code).unwrap();
            let original = catalog.lookup(&key);
            Reply::from_catalog(&catalog, key).render(&ui);
            let text = ui.get_dtc_reference_text();
            let note = text.lines().next().unwrap().strip_prefix("Nota técnica · ");
            let number = code[2..].parse::<u16>().ok();
            let reviewed = matches!(
                number,
                Some(
                    100..=124
                    | 125..=126
                    | 128
                    | 130..=141
                    | 170..=175
                    | 200..=212
                    | 300..=312
                    | 335..=344
                    | 400..=409
                    | 410..=419
                    | 420
                    | 421..=422
                    | 430
                    | 431..=432
                    | 440..=442
                    | 443
                    | 446..=447
                    | 455
                    | 456
                    | 486
                    | 491..=492
                    | 500..=503
                    | 560..=563
                    | 150..=161
                    | 606,
                )
            );
            assert_eq!(note.is_some(), reviewed, "{code}");
            if let Some(summary) = note {
                notes += 1;
                let Reference::English(english) = original else {
                    panic!("no verified original for {code}");
                };
                assert_eq!(ui.get_dtc_reference_description(), english);
                assert!(text.contains(&format!("{code} · Referência local em inglês")));
                assert!(!summary.is_empty() && !summary.contains("{}"));
                match number.unwrap() {
                    n @ 201..=212 => assert_eq!(
                        summary,
                        format!(
                            "Circuito do injetor do cilindro {} com possível interrupção elétrica",
                            n - 200
                        )
                    ),
                    n @ 301..=312 => assert_eq!(
                        summary,
                        format!("Falha de combustão no cilindro {}", n - 300)
                    ),
                    562 => assert_eq!(summary, "Tensão baixa no sistema elétrico"),
                    563 => assert_eq!(summary, "Tensão alta no sistema elétrico"),
                    130 => assert_eq!(
                        summary,
                        "Circuito do sensor de oxigénio · banco 1 · sensor 1"
                    ),
                    133 => assert_eq!(
                        summary,
                        "Circuito do sensor de oxigénio · banco 1 · sensor 1 · Resposta lenta"
                    ),
                    141 => assert_eq!(
                        summary,
                        "Circuito do sensor de oxigénio · banco 1 · sensor 2 · Circuito do aquecedor"
                    ),
                    150 => assert_eq!(
                        summary,
                        "Circuito do sensor de oxigénio · banco 2 · sensor 1"
                    ),
                    161 => assert_eq!(
                        summary,
                        "Circuito do sensor de oxigénio · banco 2 · sensor 2 · Circuito do aquecedor"
                    ),
                    125 => assert_eq!(
                        summary,
                        "Temperatura do líquido de arrefecimento insuficiente para o controlo em ciclo fechado"
                    ),
                    126 => assert_eq!(
                        summary,
                        "Temperatura do líquido de arrefecimento insuficiente para funcionamento estável"
                    ),
                    407 => assert_eq!(
                        summary,
                        "Sinal baixo no circuito do sensor B de recirculação dos gases de escape"
                    ),
                    408 => assert_eq!(
                        summary,
                        "Sinal alto no circuito do sensor B de recirculação dos gases de escape"
                    ),
                    409 => assert_eq!(
                        summary,
                        "Circuito do sensor A de recirculação dos gases de escape"
                    ),
                    421 | 431 => assert_eq!(
                        summary,
                        "Eficiência do catalisador de aquecimento abaixo do limiar previsto"
                    ),
                    422 | 432 => assert_eq!(
                        summary,
                        "Eficiência do catalisador principal abaixo do limiar previsto"
                    ),
                    486 => assert_eq!(
                        summary,
                        "Circuito do sensor B de recirculação dos gases de escape"
                    ),
                    _ => {}
                }
            }
        }
        assert_eq!(notes, 140);
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn coolant_control_notes_switch_language_without_replacing_the_local_reference() {
        let ui = crate::core_boundary_tests::headless_window();
        let catalog = DtcCatalog::load(&paths()).unwrap();
        for (code, portuguese_prefix) in [
            (
                "P0125",
                "Nota técnica · Temperatura do líquido de arrefecimento insuficiente para o controlo em ciclo fechado",
            ),
            (
                "P0126",
                "Nota técnica · Temperatura do líquido de arrefecimento insuficiente para funcionamento estável",
            ),
        ] {
            let key = DtcKey::parse(code).unwrap();
            let Reference::English(original) = catalog.lookup(&key) else {
                panic!("expected a verified generic catalogue entry for {code}");
            };

            crate::apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
            Reply::from_catalog(&catalog, key.clone()).render(&ui);
            assert!(ui.get_dtc_reference_text().starts_with(portuguese_prefix));
            assert_eq!(ui.get_dtc_reference_description(), original);

            crate::apply_ui_language(&ui, UiLanguage::English).unwrap();
            assert!(ui
                .get_dtc_reference_text()
                .starts_with(&format!("{code} · Local reference in English")));
            assert_eq!(ui.get_dtc_reference_description(), original);
        }
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn egr_notes_switch_language_without_replacing_the_local_reference() {
        let ui = crate::core_boundary_tests::headless_window();
        let catalog = DtcCatalog::load(&paths()).unwrap();
        for (code, portuguese_prefix) in [
            (
                "P0407",
                "Nota técnica · Sinal baixo no circuito do sensor B de recirculação dos gases de escape",
            ),
            (
                "P0408",
                "Nota técnica · Sinal alto no circuito do sensor B de recirculação dos gases de escape",
            ),
            (
                "P0409",
                "Nota técnica · Circuito do sensor A de recirculação dos gases de escape",
            ),
            (
                "P0486",
                "Nota técnica · Circuito do sensor B de recirculação dos gases de escape",
            ),
        ] {
            let key = DtcKey::parse(code).unwrap();
            let Reference::English(original) = catalog.lookup(&key) else {
                panic!("expected a verified generic catalogue entry for {code}");
            };
            crate::apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
            Reply::from_catalog(&catalog, key.clone()).render(&ui);
            assert!(ui.get_dtc_reference_text().starts_with(portuguese_prefix));
            assert_eq!(ui.get_dtc_reference_description(), original);

            crate::apply_ui_language(&ui, UiLanguage::English).unwrap();
            let english = ui.get_dtc_reference_text();
            assert!(english.starts_with(&format!("{code} · Local reference in English")));
            assert_eq!(ui.get_dtc_reference_description(), original);
        }
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn catalyst_notes_switch_language_without_replacing_the_local_reference() {
        let ui = crate::core_boundary_tests::headless_window();
        let catalog = DtcCatalog::load(&paths()).unwrap();
        for (code, portuguese_prefix) in [
            (
                "P0420",
                "Nota técnica · A referência indica eficiência do sistema catalítico abaixo do limiar no banco indicado; não identifica a causa nem confirma uma avaria no catalisador",
            ),
            (
                "P0430",
                "Nota técnica · A referência indica eficiência do sistema catalítico abaixo do limiar no banco indicado; não identifica a causa nem confirma uma avaria no catalisador",
            ),
            (
                "P0421",
                "Nota técnica · Eficiência do catalisador de aquecimento abaixo do limiar previsto",
            ),
            (
                "P0422",
                "Nota técnica · Eficiência do catalisador principal abaixo do limiar previsto",
            ),
            (
                "P0431",
                "Nota técnica · Eficiência do catalisador de aquecimento abaixo do limiar previsto",
            ),
            (
                "P0432",
                "Nota técnica · Eficiência do catalisador principal abaixo do limiar previsto",
            ),
        ] {
            let key = DtcKey::parse(code).unwrap();
            let Reference::English(original) = catalog.lookup(&key) else {
                panic!("expected a verified generic catalogue entry for {code}");
            };
            crate::apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
            Reply::from_catalog(&catalog, key.clone()).render(&ui);
            assert!(ui.get_dtc_reference_text().starts_with(portuguese_prefix));
            assert_eq!(ui.get_dtc_reference_description(), original);

            crate::apply_ui_language(&ui, UiLanguage::English).unwrap();
            let english = ui.get_dtc_reference_text();
            assert!(english.starts_with(&format!("{code} · Local reference in English")));
            assert_eq!(ui.get_dtc_reference_description(), original);
        }
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn evaporative_circuit_notes_switch_language_without_replacing_the_local_reference() {
        let ui = crate::core_boundary_tests::headless_window();
        let catalog = DtcCatalog::load(&paths()).unwrap();
        for (code, portuguese_prefix) in [
            (
                "P0443",
                "Nota técnica · Circuito de controlo da válvula de purga do sistema de emissões por evaporação",
            ),
            (
                "P0446",
                "Nota técnica · Circuito de controlo da ventilação do sistema de emissões por evaporação",
            ),
            (
                "P0447",
                "Nota técnica · Indicação de circuito aberto no controlo da ventilação do sistema de emissões por evaporação",
            ),
        ] {
            let key = DtcKey::parse(code).unwrap();
            let Reference::English(original) = catalog.lookup(&key) else {
                panic!("expected a verified generic catalogue entry for {code}");
            };
            crate::apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
            Reply::from_catalog(&catalog, key.clone()).render(&ui);
            assert!(ui.get_dtc_reference_text().starts_with(portuguese_prefix));
            assert_eq!(ui.get_dtc_reference_description(), original);

            crate::apply_ui_language(&ui, UiLanguage::English).unwrap();
            let english = ui.get_dtc_reference_text();
            assert!(english.starts_with(&format!("{code} · Local reference in English")));
            assert_eq!(ui.get_dtc_reference_description(), original);
        }
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn secondary_air_notes_switch_language_without_replacing_the_local_reference() {
        let ui = crate::core_boundary_tests::headless_window();
        let catalog = DtcCatalog::load(&paths()).unwrap();
        for (code, portuguese_prefix) in [
            (
                "P0410",
                "Nota técnica · A referência identifica o sistema de ar secundário; não determina a causa nem confirma uma peça avariada",
            ),
            (
                "P0411",
                "Nota técnica · A indicação de fluxo no sistema de ar secundário não determina a origem nem confirma uma peça avariada",
            ),
            (
                "P0412",
                "Nota técnica · A referência aponta para o circuito da válvula de comutação do sistema de ar secundário; não confirma que a válvula esteja avariada",
            ),
            (
                "P0413",
                "Nota técnica · A referência aponta para o circuito da válvula de comutação do sistema de ar secundário; não confirma que a válvula esteja avariada",
            ),
            (
                "P0414",
                "Nota técnica · A referência aponta para o circuito da válvula de comutação do sistema de ar secundário; não confirma que a válvula esteja avariada",
            ),
            (
                "P0415",
                "Nota técnica · A referência aponta para o circuito da válvula de comutação do sistema de ar secundário; não confirma que a válvula esteja avariada",
            ),
            (
                "P0416",
                "Nota técnica · A referência aponta para o circuito da válvula de comutação do sistema de ar secundário; não confirma que a válvula esteja avariada",
            ),
            (
                "P0417",
                "Nota técnica · A referência aponta para o circuito da válvula de comutação do sistema de ar secundário; não confirma que a válvula esteja avariada",
            ),
            (
                "P0418",
                "Nota técnica · O circuito de controlo pertence ao sistema de ar secundário; o código, por si só, não identifica a causa",
            ),
            (
                "P0419",
                "Nota técnica · O circuito de controlo pertence ao sistema de ar secundário; o código, por si só, não identifica a causa",
            ),
            (
                "P0491",
                "Nota técnica · A indicação de fluxo insuficiente não determina a causa nem confirma uma peça avariada",
            ),
            (
                "P0492",
                "Nota técnica · A indicação de fluxo insuficiente não determina a causa nem confirma uma peça avariada",
            ),
            (
                "P2257",
                "Nota técnica · O nível de sinal indicado refere-se ao circuito de controlo do sistema de ar secundário; não determina, por si só, uma avaria",
            ),
            (
                "P2258",
                "Nota técnica · O nível de sinal indicado refere-se ao circuito de controlo do sistema de ar secundário; não determina, por si só, uma avaria",
            ),
            (
                "P2259",
                "Nota técnica · O nível de sinal indicado refere-se ao circuito de controlo do sistema de ar secundário; não determina, por si só, uma avaria",
            ),
            (
                "P2260",
                "Nota técnica · O nível de sinal indicado refere-se ao circuito de controlo do sistema de ar secundário; não determina, por si só, uma avaria",
            ),
            (
                "P2430",
                "Nota técnica · A referência aponta para o circuito de fluxo/pressão do sistema de ar secundário; não identifica a origem do sinal",
            ),
            (
                "P2431",
                "Nota técnica · A indicação de gama/desempenho não confirma um sensor avariado nem identifica a causa",
            ),
            (
                "P2432",
                "Nota técnica · A indicação de nível baixo não determina, por si só, a causa nem confirma uma peça avariada",
            ),
            (
                "P2433",
                "Nota técnica · A indicação de nível alto não determina, por si só, a causa nem confirma uma peça avariada",
            ),
            (
                "P2434",
                "Nota técnica · A indicação intermitente não prova uma falha contínua nem identifica a origem do sinal",
            ),
            (
                "P2435",
                "Nota técnica · A referência aponta para o circuito de fluxo/pressão do sistema de ar secundário; não identifica a origem do sinal",
            ),
            (
                "P2436",
                "Nota técnica · A indicação de gama/desempenho não confirma um sensor avariado nem identifica a causa",
            ),
            (
                "P2437",
                "Nota técnica · A indicação de nível baixo não determina, por si só, a causa nem confirma uma peça avariada",
            ),
            (
                "P2438",
                "Nota técnica · A indicação de nível alto não determina, por si só, a causa nem confirma uma peça avariada",
            ),
            (
                "P2439",
                "Nota técnica · A indicação intermitente não prova uma falha contínua nem identifica a origem do sinal",
            ),
            (
                "P2440",
                "Nota técnica · O código indica a válvula em estado aberto, mas não prova um bloqueio mecânico nem identifica a causa",
            ),
            (
                "P2441",
                "Nota técnica · O código indica a válvula em estado fechado, mas não prova um bloqueio mecânico nem identifica a causa",
            ),
            (
                "P2442",
                "Nota técnica · O código indica a válvula em estado aberto, mas não prova um bloqueio mecânico nem identifica a causa",
            ),
            (
                "P2443",
                "Nota técnica · O código indica a válvula em estado fechado, mas não prova um bloqueio mecânico nem identifica a causa",
            ),
            (
                "P2444",
                "Nota técnica · O código indica a bomba em funcionamento, mas não confirma uma peça avariada nem determina a causa",
            ),
            (
                "P2445",
                "Nota técnica · O código indica a bomba sem funcionamento, mas não confirma uma peça avariada nem determina a causa",
            ),
            (
                "P2446",
                "Nota técnica · O código indica a bomba em funcionamento, mas não confirma uma peça avariada nem determina a causa",
            ),
            (
                "P2447",
                "Nota técnica · O código indica a bomba sem funcionamento, mas não confirma uma peça avariada nem determina a causa",
            ),
        ] {
            let key = DtcKey::parse(code).unwrap();
            let Reference::English(original) = catalog.lookup(&key) else {
                panic!("expected a verified generic catalogue entry for {code}");
            };
            crate::apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
            Reply::from_catalog(&catalog, key.clone()).render(&ui);
            assert!(
                ui.get_dtc_reference_text().starts_with(portuguese_prefix),
                "unexpected PT-PT note for {code}"
            );
            assert_eq!(ui.get_dtc_reference_description(), original);

            crate::apply_ui_language(&ui, UiLanguage::English).unwrap();
            let english = ui.get_dtc_reference_text();
            assert!(english.starts_with(&format!("{code} · Local reference in English")));
            assert_eq!(ui.get_dtc_reference_description(), original);
        }
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn switching_language_rebinds_the_same_reference_and_never_resurrects_a_note() {
        let ui = crate::core_boundary_tests::headless_window();
        let key = DtcKey::parse("P0456").unwrap();
        let catalog = DtcCatalog::load(&paths()).unwrap();
        crate::apply_ui_language(&ui, UiLanguage::English).unwrap();
        Reply::from_catalog(&catalog, key.clone()).render(&ui);
        let english = ui.get_dtc_reference_description();
        let caption = ui.get_dtc_reference_text();
        assert!(caption.starts_with("P0456 · Local reference in English"));
        crate::apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
        assert!(ui
            .get_dtc_reference_text()
            .starts_with("Nota técnica · Detetada uma fuga muito pequena"));
        assert_eq!(ui.get_dtc_reference_description(), english);
        crate::apply_ui_language(&ui, UiLanguage::English).unwrap();
        assert_eq!(ui.get_dtc_reference_text(), caption);

        crate::apply_ui_language(&ui, UiLanguage::PortuguesePortugal).unwrap();
        for status in [
            DtcLookupStatus::Loading,
            DtcLookupStatus::Unavailable,
            DtcLookupStatus::Unverified,
            DtcLookupStatus::Expired,
            DtcLookupStatus::Missing,
            DtcLookupStatus::Context,
        ] {
            Reply::from_catalog(&catalog, key.clone()).render(&ui);
            assert!(ui.get_dtc_reference_text().starts_with("Nota técnica"));
            Reply::new(status, Some(key.clone())).render(&ui);
            assert!(!ui.get_dtc_reference_text().contains("Nota técnica"));
            assert!(ui.get_dtc_reference_description().is_empty());
        }
    }

    #[test]
    fn first_lookup_loads_the_packaged_resource_and_reuses_it_for_later_requests() {
        let now = Instant::now();
        let paths = paths();
        let mut lookup = Lookup::default();
        assert_eq!(
            lookup.search(&paths, "p0300", now).status,
            DtcLookupStatus::Loading
        );
        let pending = lookup.pending.as_mut().unwrap();
        let loaded = pending.result.recv_timeout(LOAD_LIMIT).unwrap().unwrap();
        let (send, result) = sync_channel(1);
        pending.result = result;
        send.send(Ok(loaded)).unwrap();
        let first = lookup.poll(now).unwrap();
        assert_eq!(first.code, DtcKey::parse("P0300"));
        assert_eq!(first.status, DtcLookupStatus::Found);
        assert!(!first.description.is_empty());
        assert_eq!(
            lookup.search(&paths, "U0100", now).status,
            DtcLookupStatus::Found
        );
        assert!(lookup.pending.is_none());
    }
    #[test]
    fn invalid_or_contextual_search_supersedes_a_valid_pending_request() {
        let now = Instant::now();
        let paths = paths();
        for input in ["P0000", "P1000"] {
            let (mut lookup, send) = queued(now);
            lookup.search(&paths, input, now);
            send.send(DtcCatalog::load(&paths)).unwrap();
            assert!(lookup.poll(now).is_none());
        }
    }
}
