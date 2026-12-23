;; An audio source written as a WebAssembly component (ADR-0342): a tone of
;; 1,000 Hz at a quarter of full scale, one channel at 44,100 Hz. It follows
;; the world `sound-source` of wit/openrecord-plugin.wit and imports nothing.
;; Its manifest asks for `audio-source`, in format 3, host API 0.1.2.
(component
  (core module $Main
    (memory (export "memory") 1)
    ;; The tone as a point that turns: its height is the sample.
    (global $x (mut f64) (f64.const 0.25))
    (global $y (mut f64) (f64.const 0))
    (func (export "init"))
    (func (export "tick"))
    ;; `ms` milliseconds of the tone, from 32 on. What is returned lies at 0:
    ;; the sample rate, the channels, then where the samples are and how many.
    (func (export "make-sound") (param $ms i32) (result i32)
      (local $at i32)
      (local $end i32)
      (local $turned f64)
      ;; What fits the page: Open Record asks for 20 ms at a time.
      (if (i32.gt_u (local.get $ms) (i32.const 300)) (then (unreachable)))
      (i32.store (i32.const 0) (i32.const 44100))
      (i32.store (i32.const 4) (i32.const 1))
      (i32.store (i32.const 8) (i32.const 32))
      (i32.store (i32.const 12)
        (i32.div_u (i32.mul (local.get $ms) (i32.const 441)) (i32.const 10)))
      (local.set $at (i32.const 32))
      (local.set $end
        (i32.add (i32.const 32) (i32.mul (i32.load (i32.const 12)) (i32.const 4))))
      (block $done
        (loop $next
          (br_if $done (i32.ge_u (local.get $at) (local.get $end)))
          (f32.store (local.get $at) (f32.demote_f64 (global.get $y)))
          ;; Turn by 1000/44100 of a circle.
          (local.set $turned
            (f64.sub
              (f64.mul (global.get $x) (f64.const 0.9898674727799416))
              (f64.mul (global.get $y) (f64.const 0.14199431795762676))))
          (global.set $y
            (f64.add
              (f64.mul (global.get $x) (f64.const 0.14199431795762676))
              (f64.mul (global.get $y) (f64.const 0.9898674727799416))))
          (global.set $x (local.get $turned))
          (local.set $at (i32.add (local.get $at) (i32.const 4)))
          (br $next)))
      (i32.const 0)))
  (core instance $main (instantiate $Main))
  (func (export "init") (canon lift (core func $main "init")))
  (func (export "tick") (canon lift (core func $main "tick")))
  (func (export "make-sound")
    (param "ms" u32) (result (tuple u32 u32 (list f32)))
    (canon lift (core func $main "make-sound") (memory (core memory $main "memory")))))
