use super::Buffer;

impl Buffer {
    pub fn set_content_language_detection_enabled(&mut self, enabled: bool) {
        self.content_language_detection_enabled = enabled;
    }

    pub fn content_language_detection_enabled(&self) -> bool {
        self.content_language_detection_enabled
    }

    /// Records that the user chose the language, so that new content of the file doesn't change it.
    pub fn set_language_chosen_by_user(&mut self, is_chosen: bool) {
        self.is_language_chosen_by_user = is_chosen;
    }

    pub fn is_language_chosen_by_user(&self) -> bool {
        self.is_language_chosen_by_user
    }

    /// Gives the buffer a language that the user picked.
    pub fn keep_language_chosen_by_user(&mut self) {
        self.set_content_language_detection_enabled(false);
        self.set_language_chosen_by_user(true);
    }
}
