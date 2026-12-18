/* Group dormant feature crates and non-core command subsystems after .text so
 * the active server runtime, reactor, unified command path, and ByteStore hot
 * working set pack contiguously without pulling unrelated cold modules via
 * kernel fault-around/readahead. All features remain compiled and active.
 *
 * Wildcards tolerate both legacy and v0 Rust symbol mangling (`*crate*mod*`).
 * Compatible with GNU ld (BFD) and LLD; skipped automatically when `mold` or
 * `NAZO_DISABLE_LAYOUT_SCRIPT` is configured in build.rs. */
SECTIONS {
  /* Group the standard runtime and drop glue separately from each
   * feature's code to limit the pages faulted by common startup paths. */
  .text.nazo_aux : {
    *(.text.*4core*3ptr*13drop_in_place*)
    *(.text.*3std*3sys*)
    *(.text.*3std*6thread*)
    *(.text.*3std*2io*)
    *(.text.*3std*3net*)
    *(.text.*3std*4sync*)
    *(.text.*3std*4time*)
    *(.text.*3std*2fs*)
    *(.text.*3std*5alloc*)
    *(.text.*3std*3env*)
    *(.text.*3std*4path*)
    *(.text.*3std*7process*)
  }
  /* Keep the memory command implementations together. Do not scatter
   * them among the feature modules or their persistence variants. */
  .text.nazo_collections : {
    *(.text.*10nazo_state*7durable*)
    *(.text.*10nazo_state*11persistence*)
    *(.text.*10nazo_state*11byte_memory*5scope*)
    *(.text.*10nazo_state*11byte_memory*8resident*)
    *(.text.*10nazo_state*6native*7ordered*)
    *(.text.*10nazo_state*6native*6packed*)
    *(.text.*10nazo_state*6native*6stream*)
    *(.text.*10nazo_state*6native*10sorted_set*)
    *(.text.*10nazo_state*6native*4list*)
    *(.text.*10nazo_state*6native*3set*)
    *(.text.*10nazo_state*6native*4hash*)
  }
  .text.nazo_cold : {
    *(.text.*bson*)
    *(.text.*ciborium*)
    *(.text.*serde_json*)
    *(.text.*serde_core*)
    *(.text.*regex_automata*)
    *(.text.*regex_syntax*)
    *(.text.*aho_corasick*)
    *(.text.*pagefind_stem*)
    *(.text.*snowball*)
    *(.text.*rphonetic*)
    *(.text.*geographiclib*)
    *(.text.*rstar*)
    *(.text.*3geo9algorithm*)
    *(.text.*9geo_types*)
    *(.text.*roaring*)
    *(.text.*postcard*)
    *(.text.*ryu*)
    *(.text.*half*)
    *(.text.*rustc_apfloat*)
    *(.text.*backtrace_rs*)
    *(.text.*gimli*)
    *(.text.*17nazo_state_server*8commands*)
    *(.text.*17nazo_state_server*6search*)
    *(.text.*17nazo_state_server*14search_cluster*)
    *(.text.*17nazo_state_server*18timeseries_cluster*)
    *(.text.*17nazo_state_server*7cluster*)
    *(.text.*17nazo_state_server*8sentinel*)
    *(.text.*17nazo_state_server*11replication*)
    *(.text.*17nazo_state_server*3rdb*)
    *(.text.*17nazo_state_server*7himport*)
    *(.text.*17nazo_state_server*13blocking_list*)
    *(.text.*17nazo_state_server*15blocking_stream*)
    *(.text.*17nazo_state_server*11transaction*)
    *(.text.*17nazo_state_server*8pipeline*)
    *(.text.*17nazo_state_server*8transfer*)
    *(.text.*17nazo_state_server*9published*)
    *(.text.*17nazo_state_server*8keyspace*)
    *(.text.*17nazo_state_server*5debug*)
    *(.text.*17nazo_state_server*6engine*10dyn_engine*)
    *(.text.*17nazo_state_server*7session*8controls*)
    *(.text.*17nazo_state_server*7session*4info*)
    *(.text.*17nazo_state_server*7session*6pubsub*)
    *(.text.*17nazo_state_server*6client*8tracking*)
    *(.text.*PersistedView*)
    *(.text.*Published*)
    *(.text.*Staged*)
    *(.text.*10nazo_state*6native*6search*)
    *(.text.*10nazo_state*6native*4json*)
    *(.text.*10nazo_state*6native*6vector*)
    *(.text.*10nazo_state*6native*10timeseries*)
    *(.text.*10nazo_state*6native*13probabilistic*)
    *(.text.*10nazo_state*6native*3geo*)
    *(.text.*10nazo_state*6native*3hll*)
    *(.text.*10nazo_state*6native*6bitmap*)
    *(.text.*10nazo_state*6native*5array*)
  }
  /* Keep the remaining store and dispatch code together. Otherwise every
   * visit to the core also faults in neighbouring dependency text. */
  .text.nazo_base : {
    *(.text.*10nazo_state*11byte_memory*)
    *(.text.*10nazo_state*6native*)
    *(.text.*17nazo_state_server*)
  }
}
INSERT AFTER .text;
