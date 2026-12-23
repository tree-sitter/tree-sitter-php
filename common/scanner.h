#include "tree_sitter/array.h"
#include "tree_sitter/parser.h"

#include <string.h>
#include <wchar.h>
#include <wctype.h>

enum TokenType {
    AUTOMATIC_SEMICOLON,
    ENCAPSED_STRING_CHARS,
    ENCAPSED_STRING_CHARS_AFTER_VARIABLE,
    EXECUTION_STRING_CHARS,
    EXECUTION_STRING_CHARS_AFTER_VARIABLE,
    ENCAPSED_STRING_CHARS_HEREDOC,
    ENCAPSED_STRING_CHARS_AFTER_VARIABLE_HEREDOC,
    EOF_TOKEN,
    HEREDOC_START,
    QUOTED_HEREDOC_START,
    HEREDOC_END,
    NOWDOC_STRING,
    NEW_LINE,
    QUALIFIED_NAME_PREFIX,
    RELATIVE_NAME_PREFIX,
    STRING_VARNAME,
    SENTINEL_ERROR, // Unused token used to indicate error recovery mode
};

typedef Array(int32_t) String;

static inline bool string_eq(String *self, String *other) {
    if (self->size != other->size) {
        return false;
    }
    if (self->size == 0) {
        return self->size == other->size;
    }
    return memcmp(self->contents, other->contents, self->size * sizeof(self->contents[0])) == 0;
}

typedef struct {
    bool at_end;
    String word;
} Heredoc;

static inline Heredoc heredoc_new(void) {
    return (Heredoc){.word = array_new()};
}

typedef struct {
    Array(Heredoc) heredocs;
} Scanner;

static inline void reset_heredoc(Heredoc *heredoc) {
    array_delete(&heredoc->word);
    heredoc->at_end = false;
}

static inline void advance(TSLexer *lexer) { lexer->advance(lexer, false); }

static inline void skip(TSLexer *lexer) { lexer->advance(lexer, true); }

static unsigned serialize(Scanner *scanner, char *buffer) {
    unsigned size = 0;

    buffer[size++] = (char)scanner->heredocs.size;
    for (unsigned j = 0; j < scanner->heredocs.size; j++) {
        Heredoc *heredoc = &scanner->heredocs.contents[j];
        unsigned word_size = heredoc->word.size * sizeof(heredoc->word.contents[0]);
        if (size + 5 + word_size >= TREE_SITTER_SERIALIZATION_BUFFER_SIZE) {
            return 0;
        }
        buffer[size++] = (char)heredoc->at_end;
        memcpy(&buffer[size], &heredoc->word.size, sizeof(uint32_t));
        size += sizeof(uint32_t);
        if (heredoc->word.size > 0) {
            memcpy(&buffer[size], heredoc->word.contents, word_size);
            size += word_size;
        }
    }

    return size;
}

static void deserialize(Scanner *scanner, const char *buffer, unsigned length) {
    unsigned size = 0;

    for (uint32_t i = 0; i < scanner->heredocs.size; i++) {
        reset_heredoc(array_get(&scanner->heredocs, i));
    }
    array_clear(&scanner->heredocs);

    if (length == 0) {
        return;
    }

    uint8_t open_heredoc_count = buffer[size++];
    for (unsigned i = 0; i < open_heredoc_count; i++) {
        Heredoc heredoc = heredoc_new();
        heredoc.at_end = buffer[size++];
        memcpy(&heredoc.word.size, &buffer[size], sizeof(uint32_t));
        size += sizeof(uint32_t);
        unsigned word_size = heredoc.word.size * sizeof(heredoc.word.contents[0]);
        if (word_size > 0) {
            array_reserve(&heredoc.word, heredoc.word.size);
            memcpy(heredoc.word.contents, &buffer[size], word_size);
            size += word_size;
        }
        array_push(&scanner->heredocs, heredoc);
    }

    assert(size == length);
}

static inline bool is_horizontal_whitespace(int32_t character) {
    return character == ' ' || character == '\t';
}

static inline bool is_php_whitespace(int32_t character) {
    return is_horizontal_whitespace(character) || character == '\r' || character == '\n';
}

static inline bool scan_whitespace(TSLexer *lexer) {
    for (;;) {
        while (is_php_whitespace(lexer->lookahead)) {
            advance(lexer);
        }

        if (lexer->lookahead == '/') {
            advance(lexer);

            if (lexer->lookahead == '/') {
                advance(lexer);
                while (lexer->lookahead != 0 && lexer->lookahead != '\n') {
                    advance(lexer);
                }
            } else {
                return false;
            }
        } else {
            return true;
        }
    }
}

static inline bool is_valid_name_start(int32_t character) {
    return (character >= 'a' && character <= 'z') || (character >= 'A' && character <= 'Z') ||
           character == '_' || character >= 0x80;
}

static inline bool is_valid_name_char(TSLexer *lexer) {
    return is_valid_name_start(lexer->lookahead) || (lexer->lookahead >= '0' && lexer->lookahead <= '9');
}

static inline bool is_escapable_sequence(TSLexer *lexer) {
    // Note: remember to also update the escape_sequence rule in the
    // main grammar whenever changing this method
    int32_t letter = lexer->lookahead;

    if (letter == 'n' || letter == 'r' || letter == 't' || letter == 'v' || letter == 'e' || letter == 'f' ||
        letter == '\\' || letter == '$' || letter == '"') {
        return true;
    }

    // Hex
    if (letter == 'x') {
        advance(lexer);
        return iswxdigit(lexer->lookahead);
    }

    // Unicode
    if (letter == 'u') {
        return true; // We handle the case where this is not really an escape
                     // sequence in grammar.js - this is needed to support the
                     // edge case "\u{$a}" in which case "\u" is to be
                     // interpreted as characters and {$a} as a variable
    }

    // Octal
    return iswdigit(lexer->lookahead) && lexer->lookahead >= '0' && lexer->lookahead <= '7';
}

static String scan_heredoc_word(TSLexer *lexer) {
    String result = (String)array_new();

    while (is_valid_name_char(lexer)) {
        array_push(&result, lexer->lookahead);
        advance(lexer);
    }

    return result;
}

static inline bool finish_heredoc(Scanner *scanner, TSLexer *lexer) {
    lexer->mark_end(lexer);
    lexer->result_symbol = HEREDOC_END;
    Heredoc doc = array_pop(&scanner->heredocs);
    array_delete(&doc.word);
    return true;
}

static inline bool scan_nowdoc_string(Scanner *scanner, TSLexer *lexer) {
    if (scanner->heredocs.size == 0) {
        return false;
    }

    for (bool has_content = false;; has_content = true) {
        lexer->mark_end(lexer);

        switch (lexer->lookahead) {
            case '\n':
            case '\r':
                return has_content;
            default:
                if (lexer->eof(lexer)) {
                    return false;
                }
                advance(lexer);
        }
    }

    return false;
}

static bool scan_encapsed_part_string(TSLexer *lexer, bool is_after_variable, bool is_heredoc,
                                      bool is_execution_string) {
    for (bool has_content = false;; has_content = true) {
        lexer->mark_end(lexer);

        switch (lexer->lookahead) {
            case '"':
                if (!is_heredoc && !is_execution_string) {
                    return has_content;
                }
                advance(lexer);
                break;
            case '`':
                if (is_execution_string) {
                    return has_content;
                }
                advance(lexer);
                break;
            case '\n':
            case '\r':
                if (is_heredoc) {
                    return has_content;
                }
                advance(lexer);
                break;
            case '\\':
                advance(lexer);

                // \{ should not be interpreted as an escape sequence, but both
                // should be consumed as normal characters
                if (lexer->lookahead == '{') {
                    advance(lexer);
                    break;
                }

                if (is_execution_string && lexer->lookahead == '`') {
                    return has_content;
                }

                if (is_heredoc && lexer->lookahead == '\\') {
                    advance(lexer);
                    break;
                }

                if (is_escapable_sequence(lexer)) {
                    return has_content;
                }
                break;
            case '$':
                advance(lexer);

                if (is_valid_name_start(lexer->lookahead) || lexer->lookahead == '{') {
                    return has_content;
                }
                break;
            case '-':
                if (is_after_variable) {
                    advance(lexer);
                    if (lexer->lookahead == '>') {
                        advance(lexer);
                        if (is_valid_name_char(lexer)) {
                            return has_content;
                        }
                        break;
                    }
                    break;
                }
                advance(lexer);
                break;
            case '[':
                if (is_after_variable) {
                    return has_content;
                }
                advance(lexer);
                break;
            case '{':
                advance(lexer);
                if (lexer->lookahead == '$') {
                    return has_content;
                }
                break;
            default:
                if (lexer->eof(lexer)) {
                    return false;
                }
                advance(lexer);
        }

        is_after_variable = false;
    }

    return false;
}

static bool scan(Scanner *scanner, TSLexer *lexer, const bool *valid_symbols) {
    const bool is_error_recovery = valid_symbols[SENTINEL_ERROR];

    if (is_error_recovery) {
        return false;
    }

    lexer->mark_end(lexer);

    if (valid_symbols[NEW_LINE] && scanner->heredocs.size > 0 &&
        (lexer->lookahead == '\r' || lexer->lookahead == '\n')) {
        if (lexer->lookahead == '\r') {
            advance(lexer);
        }
        if (lexer->lookahead == '\n') {
            advance(lexer);
        }
        lexer->mark_end(lexer);
        Heredoc *heredoc = array_back(&scanner->heredocs);
        while (is_horizontal_whitespace(lexer->lookahead)) {
            advance(lexer);
        }
        heredoc->at_end = true;
        for (uint32_t index = 0; index < heredoc->word.size; index++) {
            if (lexer->lookahead != heredoc->word.contents[index]) {
                heredoc->at_end = false;
                break;
            }
            advance(lexer);
        }
        heredoc->at_end = heredoc->at_end && !is_valid_name_char(lexer);
        lexer->result_symbol = NEW_LINE;
        return true;
    }

    if (scanner->heredocs.size > 0 && array_back(&scanner->heredocs)->at_end) {
        if (!valid_symbols[HEREDOC_END]) {
            return false;
        }
        while (is_horizontal_whitespace(lexer->lookahead)) {
            skip(lexer);
        }
        String word = scan_heredoc_word(lexer);
        bool matches = string_eq(&word, &array_back(&scanner->heredocs)->word);
        array_delete(&word);
        return matches && finish_heredoc(scanner, lexer);
    }

    static const struct {
        enum TokenType symbol;
        bool after_variable;
        bool heredoc;
        bool execution_string;
    } string_modes[] = {
        {.symbol = ENCAPSED_STRING_CHARS_AFTER_VARIABLE, .after_variable = true},
        {.symbol = ENCAPSED_STRING_CHARS},
        {.symbol = EXECUTION_STRING_CHARS_AFTER_VARIABLE, .after_variable = true, .execution_string = true},
        {.symbol = EXECUTION_STRING_CHARS, .execution_string = true},
        {.symbol = ENCAPSED_STRING_CHARS_AFTER_VARIABLE_HEREDOC, .after_variable = true, .heredoc = true},
        {.symbol = ENCAPSED_STRING_CHARS_HEREDOC, .heredoc = true},
    };
    for (uint32_t index = 0; index < sizeof(string_modes) / sizeof(string_modes[0]); index++) {
        if (valid_symbols[string_modes[index].symbol]) {
            lexer->result_symbol = string_modes[index].symbol;
            return scan_encapsed_part_string(lexer, string_modes[index].after_variable,
                                            string_modes[index].heredoc, string_modes[index].execution_string);
        }
    }

    if (valid_symbols[NOWDOC_STRING]) {
        lexer->result_symbol = NOWDOC_STRING;
        return scan_nowdoc_string(scanner, lexer);
    }

    if (valid_symbols[HEREDOC_START] || valid_symbols[QUOTED_HEREDOC_START]) {
        bool is_quoted = valid_symbols[QUOTED_HEREDOC_START];
        lexer->result_symbol = is_quoted ? QUOTED_HEREDOC_START : HEREDOC_START;
        Heredoc heredoc = heredoc_new();

        while (!is_quoted && is_horizontal_whitespace(lexer->lookahead)) {
            skip(lexer);
        }

        if (!is_valid_name_start(lexer->lookahead)) {
            return false;
        }
        heredoc.word = scan_heredoc_word(lexer);
        lexer->mark_end(lexer);
        if (is_quoted) {
            if (lexer->lookahead != '\'' && lexer->lookahead != '"') {
                array_delete(&heredoc.word);
                return false;
            }
            advance(lexer);
        }
        if (lexer->lookahead != '\r' && lexer->lookahead != '\n') {
            array_delete(&heredoc.word);
            return false;
        }

        array_push(&scanner->heredocs, heredoc);
        return true;
    }

    if (valid_symbols[QUALIFIED_NAME_PREFIX] || valid_symbols[RELATIVE_NAME_PREFIX] || valid_symbols[STRING_VARNAME]) {
        bool can_string_varname = valid_symbols[STRING_VARNAME] && is_valid_name_start(lexer->lookahead);
        while (is_php_whitespace(lexer->lookahead)) {
            skip(lexer);
        }
        if (is_valid_name_start(lexer->lookahead)) {
            uint32_t length = 0;
            bool is_namespace = true;
            const char namespace_word[] = "namespace";
            while (is_valid_name_char(lexer)) {
                int32_t character = lexer->lookahead;
                if (character >= 'A' && character <= 'Z') {
                    character += 'a' - 'A';
                }
                is_namespace = is_namespace && length < 9 && character == namespace_word[length];
                length++;
                advance(lexer);
            }
            is_namespace = is_namespace && length == 9;
            lexer->mark_end(lexer);
            if (can_string_varname && (lexer->lookahead == '}' || lexer->lookahead == '[')) {
                lexer->result_symbol = STRING_VARNAME;
                return true;
            }
            if (lexer->lookahead != '\\') {
                return false;
            }
            if (is_namespace && valid_symbols[RELATIVE_NAME_PREFIX]) {
                lexer->result_symbol = RELATIVE_NAME_PREFIX;
                return true;
            }
            if (valid_symbols[QUALIFIED_NAME_PREFIX]) {
                lexer->result_symbol = QUALIFIED_NAME_PREFIX;
                return true;
            }
            return false;
        }
    }

    if (!scan_whitespace(lexer)) {
        return false;
    }

    if (valid_symbols[EOF_TOKEN] && lexer->eof(lexer)) {
        lexer->result_symbol = EOF_TOKEN;
        return true;
    }

    if (valid_symbols[AUTOMATIC_SEMICOLON]) {
        lexer->result_symbol = AUTOMATIC_SEMICOLON;

        if (lexer->lookahead != '?') {
            return false;
        }

        advance(lexer);

        return lexer->lookahead == '>';
    }

    return false;
}

static inline void *external_scanner_create(void) {
    Scanner *scanner = ts_calloc(1, sizeof(Scanner));
    array_init(&scanner->heredocs);
    return scanner;
}

static inline unsigned external_scanner_serialize(void *payload, char *buffer) {
    Scanner *scanner = (Scanner *)payload;
    return serialize(scanner, buffer);
}

static inline void external_scanner_deserialize(void *payload, const char *buffer, unsigned length) {
    Scanner *scanner = (Scanner *)payload;
    deserialize(scanner, buffer, length);
}

static inline bool external_scanner_scan(void *payload, TSLexer *lexer, const bool *valid_symbols) {
    Scanner *scanner = (Scanner *)payload;
    return scan(scanner, lexer, valid_symbols);
}

static inline void external_scanner_destroy(void *payload) {
    Scanner *scanner = (Scanner *)payload;
    for (size_t i = 0; i < scanner->heredocs.size; i++) {
        array_delete(&scanner->heredocs.contents[i].word);
    }
    array_delete(&scanner->heredocs);
    ts_free(scanner);
}
