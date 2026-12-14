(define (loop i acc) (if (= i 0) acc (loop (- i 1) (+ acc (mod i 7)))))
(display (loop 3000000 0)) (newline)
