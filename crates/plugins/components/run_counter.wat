;; Run counter: the example component plugin (ADR-0311).
;;
;; Counts how many times it was started, in its own storage, and tells the
;; user. It is written by hand in the WebAssembly text format, so that
;; building it takes no WebAssembly tool: the tests turn it into a binary
;; component with the `wat` crate. Its manifest asks for `notify` and
;; `storage`. The world it follows is `wit/openrecord-plugin.wit`.
(component
  (import "openrecord:plugin/types@0.1.0" (instance $types
    (type $refusal (enum "not-granted" "over-quota" "invalid" "failed"))
    (export "refusal" (type (eq $refusal)))))
  (alias export $types "refusal" (type $refusal))

  (import "openrecord:plugin/notify@0.1.0" (instance $notify
    (alias outer 1 $refusal (type $outer))
    (export "refusal" (type $refusal (eq $outer)))
    (export "show" (func (param "text" string) (result (result (error $refusal)))))))

  (import "openrecord:plugin/storage@0.1.0" (instance $storage
    (alias outer 1 $refusal (type $outer))
    (export "refusal" (type $refusal (eq $outer)))
    (export "store" (func (param "key" string) (param "value" string)
      (result (result (error $refusal)))))
    (export "load" (func (param "key" string)
      (result (result (option string) (error $refusal)))))))

  ;; The memory, and the allocator the host puts loaded text in. Nothing
  ;; is freed: one short text is loaded in a run.
  (core module $Memory
    (memory (export "memory") 1)
    (global $free (mut i32) (i32.const 1024))
    (func (export "realloc") (param i32 i32) (param $align i32) (param $size i32) (result i32)
      (local $at i32)
      (local.set $at
        (i32.and
          (i32.sub (i32.add (global.get $free) (local.get $align)) (i32.const 1))
          (i32.sub (i32.const 0) (local.get $align))))
      (global.set $free (i32.add (local.get $at) (local.get $size)))
      (local.get $at)))
  (core instance $memory (instantiate $Memory))

  (core func $show (canon lower (func $notify "show") (memory (core memory $memory "memory"))))
  (core func $store (canon lower (func $storage "store") (memory (core memory $memory "memory"))))
  (core func $load (canon lower (func $storage "load")
    (memory (core memory $memory "memory")) (realloc (core func $memory "realloc"))))

  (core module $Main
    (import "memory" "memory" (memory 1))
    (import "host" "show" (func $show (param i32 i32 i32)))
    (import "host" "store" (func $store (param i32 i32 i32 i32 i32)))
    (import "host" "load" (func $load (param i32 i32 i32)))
    ;; 0: the host's answers. 64: the key. 128: the text, whose number
    ;; is written backwards, ending at 256, then moved after it.
    (data (i32.const 64) "runs")
    (data (i32.const 128) "Runs so far: ")

    ;; The number kept as text, 0 when nothing was kept.
    (func $kept (result i32)
      (local $at i32) (local $end i32) (local $count i32)
      (call $load (i32.const 64) (i32.const 4) (i32.const 0))
      ;; Refused, or no value under the key.
      (if (i32.load8_u (i32.const 0)) (then (return (i32.const 0))))
      (if (i32.eqz (i32.load8_u (i32.const 4))) (then (return (i32.const 0))))
      (local.set $at (i32.load (i32.const 8)))
      (local.set $end (i32.add (local.get $at) (i32.load (i32.const 12))))
      (block $done
        (loop $digit
          (br_if $done (i32.ge_u (local.get $at) (local.get $end)))
          (local.set $count
            (i32.add
              (i32.mul (local.get $count) (i32.const 10))
              (i32.sub (i32.load8_u (local.get $at)) (i32.const 48))))
          (local.set $at (i32.add (local.get $at) (i32.const 1)))
          (br $digit)))
      (local.get $count))

    (func (export "init")
      (local $count i32) (local $at i32) (local $length i32)
      (local.set $count (i32.add (call $kept) (i32.const 1)))
      (local.set $at (i32.const 256))
      (loop $digit
        (local.set $at (i32.sub (local.get $at) (i32.const 1)))
        (i32.store8 (local.get $at)
          (i32.add (i32.rem_u (local.get $count) (i32.const 10)) (i32.const 48)))
        (local.set $count (i32.div_u (local.get $count) (i32.const 10)))
        (br_if $digit (local.get $count)))
      (local.set $length (i32.sub (i32.const 256) (local.get $at)))
      (call $store (i32.const 64) (i32.const 4) (local.get $at) (local.get $length)
        (i32.const 0))
      (memory.copy (i32.const 141) (local.get $at) (local.get $length))
      (call $show (i32.const 128) (i32.add (i32.const 13) (local.get $length))
        (i32.const 0)))

    ;; Nothing to do while it runs.
    (func (export "tick")))
  (core instance $main (instantiate $Main
    (with "memory" (instance $memory))
    (with "host" (instance
      (export "show" (func $show))
      (export "store" (func $store))
      (export "load" (func $load))))))

  (func (export "init") (canon lift (core func $main "init")))
  (func (export "tick") (canon lift (core func $main "tick"))))
