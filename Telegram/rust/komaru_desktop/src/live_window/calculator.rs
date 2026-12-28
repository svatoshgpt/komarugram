use super::*;
use komaru_desktop::calculator::{Rates, Results};
use std::time::Instant;

#[derive(Default)]
pub(super) struct Calculator {
    rates: Rates,
    pub(super) results: Results,
    retry: Option<Instant>,
    loading: bool,
    pub(super) awaiting: Option<(i64, String)>,
}

impl LiveWindow {
    pub(super) fn calculate(&mut self, auto: bool, cx: &mut Context<Self>) {
        self.calculator.results = Results::default();
        self.calculator.awaiting = None;
        if self.preferences.disable_calculator
            || self.session.stage != Stage::Ready
            || self.search_mode
            || self.borrowed()
            || self.editor.composing()
            || !self.editor.value.contains('=')
        {
            return;
        }
        let currency = if self.preferences.usd_currency {
            "USD"
        } else {
            "RUB"
        };
        let calc = &mut self.calculator;
        let editor = &mut self.editor;
        calc.results = calc.rates.calculate(&editor.value, currency);
        if auto
            && calc
                .results
                .insert(&mut editor.value, &mut editor.caret, true)
        {
            editor.clear_selection();
            calc.results = calc.rates.calculate(&editor.value, currency);
        }
        if auto && calc.results.missing {
            calc.awaiting = Some((self.session.history.chat, editor.value.clone()));
        }
        if !calc.results.missing
            || calc.loading
            || self.connection.is_none()
            || calc.retry.is_some_and(|time| Instant::now() < time)
        {
            return;
        }
        calc.loading = true;
        cx.spawn(async move |view, cx| {
            let rates = cx
                .background_executor()
                .spawn(async { Rates::fetch() })
                .await;
            let _ = view.update(cx, |v, cx| {
                v.calculator.loading = false;
                v.calculator.rates = rates;
                v.calculator.retry = Some(Instant::now() + Duration::from_secs(60));
                let apply = v
                    .calculator
                    .awaiting
                    .take()
                    .is_some_and(|(chat, original)| {
                        v.session.history.chat == chat && v.editor.value == original
                    });
                v.calculate(apply, cx);
                if apply {
                    v.draft_changed(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn accept_calculation(&mut self, cx: &mut Context<Self>) -> bool {
        if self.session.stage != Stage::Ready
            || self.search_mode
            || self.borrowed()
            || self.editor.composing()
            || self.preferences.disable_calculator
        {
            return false;
        }
        self.calculate(false, cx);
        if self
            .calculator
            .results
            .insert(&mut self.editor.value, &mut self.editor.caret, false)
        {
            self.editor.clear_selection();
            self.calculator.results = Results::default();
            self.draft_changed(cx);
            cx.notify();
            return true;
        }
        false
    }

    pub(super) fn calculation_label(&self) -> Option<String> {
        let calc = &self.calculator;
        calc.results.label(self.preferences.english).or_else(|| {
            calc.results.missing.then(|| {
                if calc.loading {
                    self.preferences
                        .text("Загрузка курсов…", "Loading exchange rates…")
                        .to_owned()
                } else {
                    self.preferences
                        .text("Курс недоступен", "Exchange rate unavailable")
                        .to_owned()
                }
            })
        })
    }
}
