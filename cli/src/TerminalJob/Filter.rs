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
    State: State,
    Utf8: Vec<u8>,
}

impl Filter {
    pub fn Push(&mut self, Bytes: &[u8], Finished: bool) -> String {
        let mut Input = std::mem::take(&mut self.Utf8);
        Input.extend_from_slice(Bytes);
        let mut Text = String::new();
        let mut Offset = 0;
        while Offset < Input.len() {
            match std::str::from_utf8(&Input[Offset..]) {
                Ok(Valid) => {
                    for Character in Valid.chars() {
                        self.Character(Character, &mut Text);
                    }
                    break;
                }
                Err(Error) => {
                    let End = Offset + Error.valid_up_to();
                    for Character in std::str::from_utf8(&Input[Offset..End])
                        .expect("Validated UTF-8 prefix")
                        .chars()
                    {
                        self.Character(Character, &mut Text);
                    }
                    if let Some(Length) = Error.error_len() {
                        self.Character('\u{fffd}', &mut Text);
                        Offset = End + Length;
                    } else {
                        if Finished {
                            self.Character('\u{fffd}', &mut Text);
                        } else {
                            self.Utf8.extend_from_slice(&Input[End..]);
                        }
                        break;
                    }
                }
            }
        }
        Text
    }

    fn Character(&mut self, Character: char, Output: &mut String) {
        match self.State {
            State::Text => match Character {
                '\u{1b}' => self.State = State::Escape,
                '\u{90}' | '\u{98}' | '\u{9d}' | '\u{9e}' | '\u{9f}' => {
                    self.State = State::String(Character == '\u{9d}');
                }
                '\u{9b}' => Output.push_str("\u{1b}["),
                '\u{7}' | '\u{80}'..='\u{9f}' => {}
                _ => Output.push(Character),
            },
            State::Escape => {
                self.State = State::Text;
                match Character {
                    '\u{18}' | '\u{1a}' => Output.push(Character),
                    '\u{0}'..='\u{1f}' | '\u{7f}' if Character != '\u{1b}' => {
                        self.State = State::Escape
                    }
                    '\u{90}' | '\u{98}' | '\u{9d}' | '\u{9e}' | '\u{9f}' => {
                        self.State = State::String(Character == '\u{9d}')
                    }
                    '\u{9b}' => Output.push_str("\u{1b}["),
                    Character if !Character.is_ascii() => {
                        Output.push('\u{18}');
                        if !Character.is_control() {
                            Output.push(Character);
                        }
                    }
                    ']' | 'P' | 'X' | '^' | '_' => self.State = State::String(Character == ']'),
                    '\u{1b}' => self.State = State::Escape,
                    '\\' => {}
                    _ => {
                        Output.push('\u{1b}');
                        Output.push(Character);
                    }
                }
            }
            State::String(Osc) => match Character {
                '\u{1b}' => self.State = State::StringEscape(Osc),
                '\u{9c}' | '\u{18}' | '\u{1a}' => self.State = State::Text,
                '\u{7}' if Osc => self.State = State::Text,
                _ => {}
            },
            State::StringEscape(Osc) => match Character {
                '\\' | '\u{9c}' | '\u{18}' | '\u{1a}' => self.State = State::Text,
                '\u{7}' if Osc => self.State = State::Text,
                '\u{1b}' => {}
                _ => self.State = State::String(Osc),
            },
        }
    }
}
