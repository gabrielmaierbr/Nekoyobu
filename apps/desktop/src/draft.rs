//! O que se está escrevendo no chat, em quantas linhas for.

use std::ops::Deref;

use iced::widget::text_editor::{Action, Content, Cursor, Motion, Position};
use nekoyobu_network::MAX_TEXT_LETTERS;

/// O texto, e o campo em que ele aparece. Os dois sempre dizem o mesmo.
#[derive(Default)]
pub struct Draft {
    text: String,
    field: Content,
}

impl std::fmt::Debug for Draft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Draft").field(&self.text).finish()
    }
}

impl Deref for Draft {
    type Target = str;

    fn deref(&self) -> &str {
        &self.text
    }
}

impl PartialEq<&str> for Draft {
    fn eq(&self, other: &&str) -> bool {
        self.text == *other
    }
}

impl From<String> for Draft {
    fn from(text: String) -> Self {
        let mut draft = Self::default();
        draft.set(&text);
        draft
    }
}

impl Draft {
    pub const fn field(&self) -> &Content {
        &self.field
    }

    /// Troca tudo, com o cursor no fim.
    pub fn set(&mut self, text: &str) {
        self.text = text.chars().take(MAX_TEXT_LETTERS).collect();
        self.field = Content::with_text(&self.text);
        self.field.perform(Action::Move(Motion::DocumentEnd));
    }

    /// O que a pessoa fez no campo.
    pub fn act(&mut self, action: Action) {
        // Abaixo da última linha ou acima da primeira, a seta não some com o cursor.
        let is_edit = action.is_edit();
        self.field.perform(action);
        if !is_edit {
            return;
        }
        self.text = self.field.text();
        // Uma linha vazia no fim não se perde ao ler o campo.
        while self.text.ends_with('\r') {
            self.text.pop();
        }
        if self.text.chars().count() > MAX_TEXT_LETTERS {
            let text = std::mem::take(&mut self.text);
            self.set(&text);
        }
    }

    /// Escreve ali, como se fosse digitado.
    #[cfg(test)]
    pub fn paste(&mut self, text: &str) {
        self.act(Action::Edit(iced::widget::text_editor::Edit::Paste(std::sync::Arc::new(
            text.to_owned(),
        ))));
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Tudo o que estava escrito, e o campo fica vazio.
    pub fn take(&mut self) -> String {
        std::mem::take(self).text
    }

    /// Põe o cursor nesta letra.
    pub fn move_to(&mut self, letter: usize) {
        let before: String = self.text.chars().take(letter).collect();
        let line = before.matches('\n').count();
        let column = before.rsplit('\n').next().map_or(0, str::len);
        self.field.move_to(Cursor { position: Position { line, column }, selection: None });
    }

    pub fn lines(&self) -> usize {
        self.field.line_count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_field_and_the_text_say_the_same() {
        let mut draft = Draft::from("oi".to_owned());
        draft.act(Action::Edit(iced::widget::text_editor::Edit::Enter));
        draft.act(Action::Edit(iced::widget::text_editor::Edit::Insert('é')));
        assert_eq!((&*draft, draft.lines()), ("oi\né", 2));
        draft.move_to(3);
        draft.act(Action::Edit(iced::widget::text_editor::Edit::Insert('l')));
        assert_eq!(&*draft, "oi\nlé");
        draft.paste("á\nb");
        assert_eq!(&*draft, "oi\nlá\nbé");
        assert_eq!(draft.take(), "oi\nlá\nbé");
        assert!(draft.is_empty() && draft.field().text().is_empty());
        // Não passa do que o chat aceita.
        draft.paste(&"a".repeat(MAX_TEXT_LETTERS + 9));
        assert_eq!(draft.len(), MAX_TEXT_LETTERS);
        assert_eq!(draft.field().text().len(), MAX_TEXT_LETTERS);
    }
}
