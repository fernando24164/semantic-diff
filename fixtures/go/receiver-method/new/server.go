package main

type Server struct {
	port int
}

func (s *Server) Start(port int) int {
	first := port + 1
	second := first * 2
	return second * 2
}
