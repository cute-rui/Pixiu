#include <stdint.h>
void * _Nonnull pixiuNew(uint64_t id, void (* _Nonnull handle)(uint64_t, const char * _Nonnull, void * _Nonnull));
void * _Nonnull pixiuView(void * _Nonnull app);
void pixiuAnswer(void * _Nonnull call, const char * _Nullable json);
void pixiuDrop(void * _Nonnull app);
