typedef struct TornanteSession TornanteSession;
TornanteSession *tornante_open(const char *secrets);
const char *tornante_step(TornanteSession *session, const char *input);
void tornante_close(TornanteSession *session);
