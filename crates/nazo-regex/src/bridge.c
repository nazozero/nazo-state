#include <stddef.h>
#include <stdlib.h>
#include "tre.h"

/* The bundled byte-only TRE sources are from Redis 8.12.0, commit
 * 215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2. See vendor/LICENSE. */
void *nazo_regex_compile(const unsigned char *pattern, size_t length,
                         int nocase, int *error) {
    regex_t *expression = calloc(1, sizeof(*expression));
    if (expression == NULL) {
        *error = REG_ESPACE;
        return NULL;
    }
    int flags = REG_EXTENDED | REG_NOSUB | REG_USEBYTES;
    if (nocase) flags |= REG_ICASE;
    *error = tre_regncompb(expression, (const char *)pattern, length, flags);
    if (*error != REG_OK) {
        free(expression);
        return NULL;
    }
    if (tre_have_backrefs(expression)) {
        tre_regfree(expression);
        free(expression);
        *error = -1;
        return NULL;
    }
    return expression;
}

int nazo_regex_matches(const void *expression, const unsigned char *value, size_t length) {
    return tre_regnexecb((const regex_t *)expression, (const char *)value, length, 0, NULL, 0);
}

void nazo_regex_free(void *expression) {
    tre_regfree((regex_t *)expression);
    free(expression);
}

size_t nazo_regex_error(int error, char *buffer, size_t length) {
    return tre_regerror(error, NULL, buffer, length);
}
