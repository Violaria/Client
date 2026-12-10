/** Control strings have no client authority and retain no payload, even across chunks. */
export class Filter {
  private decoder = new TextDecoder();
  private state: 'text' | 'escape' | 'string' | 'stringEscape' = 'text';
  private osc = false;
  push(bytes: Uint8Array, finished = false): string {
    let output = '';
    for (const character of this.decoder.decode(bytes, { stream: !finished })) {
      const code = character.codePointAt(0)!;
      if (this.state === 'text') {
        if (code === 27) this.state = 'escape';
        else if ([0x90, 0x98, 0x9d, 0x9e, 0x9f].includes(code)) {
          this.state = 'string';
          this.osc = code === 0x9d;
        } else if (code === 0x9b) output += '\x1b[';
        else if (code !== 7 && (code < 0x80 || code > 0x9f)) output += character;
      } else if (this.state === 'escape') {
        this.state = 'text';
        if (code === 0x18 || code === 0x1a) output += character;
        else if ((code < 32 || code === 127) && code !== 27) this.state = 'escape';
        else if ([0x90, 0x98, 0x9d, 0x9e, 0x9f].includes(code)) {
          this.state = 'string';
          this.osc = code === 0x9d;
        } else if (code === 0x9b) output += '\x1b[';
        else if (code > 127) output += '\x18' + (code > 0x9f ? character : '');
        else if (']PX^_'.includes(character)) {
          this.state = 'string';
          this.osc = character === ']';
        } else if (code === 27) this.state = 'escape';
        else if (character !== '\\') output += '\x1b' + character;
      } else if (
        [0x9c, 0x18, 0x1a].includes(code) ||
        (this.osc && code === 7) ||
        (this.state === 'stringEscape' && character === '\\')
      ) {
        this.state = 'text';
      } else this.state = code === 27 ? 'stringEscape' : 'string';
    }
    return output;
  }
}
