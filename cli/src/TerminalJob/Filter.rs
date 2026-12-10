//! Drop terminal control strings without retaining their payloads across frames.
#[derive(Default)]
enum State {
    #[default]
    Text,
    Escape,
    String(bool),
    StringEscape(bool),
}

#[derive(Default)]
pub struct Filter {
    state: State,
    utf8: Vec<u8>,
}

impl Filter {
    pub fn push(&mut self, bytes: &[u8], finished: bool) -> String {
        let mut input = std::mem::take(&mut self.utf8);
        input.extend_from_slice(bytes);
        let mut text = String::new();
        let mut offset = 0;
        while offset < input.len() {
            match std::str::from_utf8(&input[offset..]) {
                Ok(valid) => {
                    for character in valid.chars() {
                        self.character(character, &mut text);
                    }
                    break;
                }
                Err(error) => {
                    let end = offset + error.valid_up_to();
                    for character in std::str::from_utf8(&input[offset..end])
                        .expect("Validated UTF-8 prefix")
                        .chars()
                    {
                        self.character(character, &mut text);
                    }
                    if let Some(length) = error.error_len() {
                        self.character('\u{fffd}', &mut text);
                        offset = end + length;
                    } else {
                        if finished {
                            self.character('\u{fffd}', &mut text);
                        } else {
                            self.utf8.extend_from_slice(&input[end..]);
                        }
                        break;
                    }
                }
            }
        }
        text
    }

    fn character(&mut self, character: char, output: &mut String) {
        match self.state {
            State::Text => match character {
                '\u{1b}' => self.state = State::Escape,
                '\u{90}' | '\u{98}' | '\u{9d}' | '\u{9e}' | '\u{9f}' => {
                    self.state = State::String(character == '\u{9d}');
                }
                '\u{9b}' => output.push_str("\u{1b}["),
                '\u{7}' | '\u{80}'..='\u{9f}' => {}
                _ => output.push(character),
            },
            State::Escape => {
                self.state = State::Text;
                match character {
                    '\u{18}' | '\u{1a}' => output.push(character),
                    '\u{0}'..='\u{1f}' | '\u{7f}' if character != '\u{1b}' => {
                        self.state = State::Escape
                    }
                    '\u{90}' | '\u{98}' | '\u{9d}' | '\u{9e}' | '\u{9f}' => {
                        self.state = State::String(character == '\u{9d}')
                    }
                    '\u{9b}' => output.push_str("\u{1b}["),
                    character if !character.is_ascii() => {
                        output.push('\u{18}');
                        if !character.is_control() {
                            output.push(character);
                        }
                    }
                    ']' | 'P' | 'X' | '^' | '_' => self.state = State::String(character == ']'),
                    '\u{1b}' => self.state = State::Escape,
                    '\\' => {}
                    _ => {
                        output.push('\u{1b}');
                        output.push(character);
                    }
                }
            }
            State::String(osc) => match character {
                '\u{1b}' => self.state = State::StringEscape(osc),
                '\u{9c}' | '\u{18}' | '\u{1a}' => self.state = State::Text,
                '\u{7}' if osc => self.state = State::Text,
                _ => {}
            },
            State::StringEscape(osc) => match character {
                '\\' | '\u{9c}' | '\u{18}' | '\u{1a}' => self.state = State::Text,
                '\u{7}' if osc => self.state = State::Text,
                '\u{1b}' => {}
                _ => self.state = State::String(osc),
            },
        }
    }
}
