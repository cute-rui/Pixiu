#include <stdint.h>
void * _Nonnull pixiuNew(uint64_t id, void (* _Nonnull handle)(uint64_t, const char * _Nonnull, void * _Nonnull));
void * _Nonnull pixiuView(void * _Nonnull app);
void pixiuConnection(void * _Nonnull app, const char * _Nonnull json);
void pixiuAnswer(void * _Nonnull call, const char * _Nullable json);
void pixiuDrop(void * _Nonnull app);

// Read the current resolver list on demand, including IPv6-only networks.
#include <resolv.h>
#include <netdb.h>
static inline NSString * _Nonnull pixiuResolvers(void) {
    struct __res_state state = {0};
    if (res_ninit(&state) != 0) return @"";
    union res_sockaddr_union servers[MAXNS] = {0};
    int count = res_getservers(&state, servers, MAXNS);
    NSMutableArray<NSString *> *addresses = [NSMutableArray array];
    for (int i = 0; i < count && i < MAXNS; i++) {
        const struct sockaddr *sa = (const struct sockaddr *)&servers[i];
        char host[NI_MAXHOST];
        if (getnameinfo(sa, sa->sa_len, host, sizeof(host), NULL, 0, NI_NUMERICHOST) == 0)
            [addresses addObject:[NSString stringWithUTF8String:host]];
    }
    res_ndestroy(&state);
    return [addresses componentsJoinedByString:@"\n"];
}
