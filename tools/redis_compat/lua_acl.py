"""Compare Lua's non-executing ACL checks with Redis 8.12."""
from contextlib import closing

from compat_support import compare_modes
from lua_boundary import server
from matrix import reference
from wire import Connection


def exercise(port, version):
    with (closing(Connection(port, version)) as admin,
          closing(Connection(port, version)) as limited):
        assert admin.request("SET", "probe:allowed:key", "unchanged") == ["+", "OK"]
        assert admin.request("ACL", "SETUSER", "probe", "on", ">fixture",
                             "~probe:allowed:*", "-@all", "+eval_ro",
                             "+fcall_ro", "+get", "+mget", "+ping", "+publish",
                             "resetchannels", "&probe:allowed:*") == ["+", "OK"]
        assert limited.request("AUTH", "probe", "fixture") == ["+", "OK"]
        assert admin.request("ACL", "LOG", "RESET") == ["+", "OK"]
        lib = ("#!lua name=acl_oracle\n"
               "redis.register_function{function_name='check_acl',"
               "callback=function(keys,args) local test=redis.acl_check_cmd;"
               "return {test('GET',args[1]) and 1 or 0,"
               "test('SET',args[1],7) and 1 or 0,"
               "test('GET',args[2]) and 1 or 0} end,flags={'no-writes'}}")
        return [
            ("unrestricted command and no side effect", admin.request("EVAL_RO", """
                local t=redis.acl_check_cmd
                return {type(t('GET','probe:allowed:key')),t('SET','probe:allowed:key',7) and 1 or 0,
                        t('CONFIG','GET','maxmemory') and 1 or 0}
            """, 0)),
            ("probe the current user's commands and keys", limited.request("EVAL_RO", """
                local t=redis.acl_check_cmd
                return {t('PING') and 1 or 0,t('GeT','probe:allowed:key') and 1 or 0,
                        t('GET','probe:denied:key') and 1 or 0,
                        t('SET','probe:allowed:key','unwanted') and 1 or 0,
                        t('CONFIG','GET','maxmemory') and 1 or 0,
                        t('MGET','probe:allowed:key','probe:allowed:other') and 1 or 0,
                        t('MGET','probe:allowed:key','probe:denied:key') and 1 or 0,
                        t('PUBLISH','probe:allowed:channel','example') and 1 or 0,
                        t('PUBLISH','probe:denied:channel','example') and 1 or 0}
            """, 0)),
            ("bad argv, unknown command, unknown subcommand and arity raise",
             admin.request("EVAL_RO", """
                local t=redis.acl_check_cmd
                return {(not pcall(t)) and 1 or 0,(not pcall(t,'GET',{})) and 1 or 0,
                        (not pcall(t,'NOTACOMMAND')) and 1 or 0,
                        (not pcall(t,'CONFIG','NOTASUBCOMMAND')) and 1 or 0,
                        (not pcall(t,'GET')) and 1 or 0,
                        (not pcall(t,'GET','a','b')) and 1 or 0}
             """, 0)),
            ("load ACL-checking function as administrator", admin.request("FUNCTION", "LOAD", lib)),
            ("function checks the caller, not the loading user",
             limited.request("FCALL_RO", "check_acl", 0, "probe:allowed:key", "probe:denied:key")),
            ("same function checks administrator independently",
             admin.request("FCALL_RO", "check_acl", 0, "probe:allowed:key", "probe:denied:key")),
            ("failed probes are not command-denial logs", admin.request("ACL", "LOG")),
            ("probing SET did not execute it", admin.request("GET", "probe:allowed:key")),
        ]


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise)
